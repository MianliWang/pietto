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

use std::collections::{HashMap, HashSet};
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
    Producer, RowBody, RowColumn, SQLSymbol, Scan, Unit, inline_body, inline_chain, inline_values,
    spliced_value_nodes, unit_column,
};
use crate::_project::project_sql_emission_contract::{
    CompiledPreparedEmission, PreparedEmission, emission_origin_subjects,
};
use crate::_project::project_sql_emission_joins::{
    JoinBody, JoinColumn, JoinInput, JoinOutput, SENTINEL, null_rejected_ports,
};
use crate::_project::project_sql_emission_nested::{
    self as collecting, CollectLateral, CollectOrdinal,
};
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
use pietto_sql::sql::server_limits::value_spaces;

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
                    Scanned::SQLScan(_) => read(w, &c.input_port.r#ref, &c.source_port.r#ref)?,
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
    if !select.ctes.is_empty() {
        w.syntax("WITH ", "with", &scope)?;
        for (i, cte) in select.ctes.iter().enumerate() {
            let reference = Subject::from(&cte.definition.original.r#ref());
            if i > 0 {
                w.syntax(", ", "cte_separator", &reference)?;
            }
            w.identifier(&cte.symbol.name, "cte_name", &reference)?;
            w.syntax(" (", "cte_columns_open", &reference)?;
            for (j, symbol) in cte.columns.iter().enumerate() {
                let binding = Subject::from(&symbol.binding);
                if j > 0 {
                    w.syntax(", ", "terminal_separator", &binding)?;
                }
                w.identifier(&symbol.name, "terminal_column", &binding)?;
            }
            w.syntax(") AS (", "cte_body_open", &reference)?;
            body(&mut w, &cte.body, &reference)?;
            w.syntax(")", "cte_body_close", &reference)?;
        }
        let with_body = Subject::from(&select.definition.original.r#ref());
        w.syntax(" ", "with_body", &with_body)?;
    }
    body(&mut w, select, &scope)?;
    w.rendered(crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLSelect(
        select.clone(),
    ))
}

/// py: `_project/project_sql_emission_rendering.py:227`
pub const OPERATORS: &[(&str, &[&str])] = &[
    (
        "arithmetic",
        &[
            "binary_open",
            "arithmetic_operator",
            "binary_close",
            "binary",
        ],
    ),
    (
        "logical",
        &["binary_open", "logical_operator", "binary_close", "binary"],
    ),
    (
        "comparison",
        &[
            "comparison_open",
            "comparison_operator",
            "comparison_close",
            "comparison",
        ],
    ),
];

/// The operator spelling for an already resolved binary expression.
pub(super) fn operator_token(node: &SQLOperation, operator: &str) -> Option<String> {
    if node.kind == "comparison" {
        return rows::COMPARISONS
            .iter()
            .find(|(k, _)| *k == operator)
            .map(|(_, v)| (*v).to_owned());
    }
    let storage = &node.realization.storage;
    if operator == "/"
        && storage.len() == 1
        && storage
            .get("kind")
            .is_some_and(|kind| rows::str_is(kind, "my_bigint"))
    {
        // R08: MySQL `/` of integers is DECIMAL; DIV truncates toward zero as PostgreSQL's
        // integer `/` does.
        return Some(" DIV ".to_owned());
    }
    let operator = if node.kind == "logical" {
        operator.to_uppercase()
    } else {
        operator.to_owned()
    };
    Some(format!(" {operator} "))
}

/// A family-specific spelling for a scalar call.
fn call_spelling(family: &str, name: &str) -> Option<&'static str> {
    let table: &[(&str, &'static str)] = match family {
        "postgres" => &[
            ("lower", "lower"),
            ("upper", "upper"),
            ("trim", "trim"),
            ("len", "length"),
            ("replace", "replace"),
            ("abs", "abs"),
            ("nullif", "NULLIF"),
            ("coalesce", "COALESCE"),
            // PostgreSQL concat() skips NULL; `||` is NULL when any argument is.
            ("concat", ""),
        ],
        "mysql" => &[
            ("lower", "LOWER"),
            ("upper", "UPPER"),
            ("trim", "TRIM"),
            ("len", "CHAR_LENGTH"),
            ("replace", "REPLACE"),
            ("concat", "CONCAT"),
            ("abs", "ABS"),
            ("nullif", "NULLIF"),
            ("coalesce", "COALESCE"),
        ],
        _ => return None,
    };
    table.iter().find(|(k, _)| *k == name).map(|(_, v)| *v)
}

fn unrenderable(what: &str) -> Raised {
    Raised::value_error(&format!("unrenderable {what}"))
}

/// Whether `value` is a `now()` read, the statement clock (`project_refinement_rendering._now`).
pub fn now(value: &RowValue) -> bool {
    matches!(value, RowValue::SQLOperation(operation)
        if operation.kind == "scalar_call"
            && operation.original.callee_name() == Some("now")
            && operation.operands.is_empty())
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
    /// Whether MySQL reads the conditions being written inside an outer JOIN.
    outer: bool,
    /// The existence and membership tests of such a condition that compare with 1.
    compared: Vec<Arc<SQLBlockRead>>,
    /// `null_extensions` of a MySQL statement.
    markers: HashMap<PlanRef, Arc<StageColumn>>,
    /// The units that a LIMIT keeps MySQL from merging, so that it pushes no condition into them
    /// and computes none of their values again for a missing row: those of `null_extensions`,
    /// among them the LATERAL bodies of `unmerged_lets`.
    stored: HashSet<Unit>,
    /// `nullable_units` of a MySQL statement, and its `mysql_copies`.
    nullable: HashSet<Unit>,
    copied: HashSet<Unit>,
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
            outer: false,
            compared: Vec::new(),
            markers: HashMap::new(),
            stored: HashSet::new(),
            nullable: HashSet::new(),
            copied: HashSet::new(),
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
        self.emit(text, "syntax", role, subject)
    }

    /// py: line 298
    pub fn identifier(&mut self, value: &str, role: &str, subject: &Subject) -> Raises<()> {
        let quote = self.quote;
        let text = format!("{quote}{}{quote}", value.replace(quote, &quote.repeat(2)));
        self.emit(&text, "identifier", role, subject)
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

    /// py: line 316
    pub fn constant(&mut self, value: &Constant) -> Raises<()> {
        let ast = self.ast;
        let nodes = parameters::value_nodes(value);
        let (leaf, wrappers) = nodes
            .split_last()
            .ok_or_else(|| unrenderable("empty constant"))?;
        let mut opened = Vec::new();
        for node in wrappers {
            opened.push((node, self.offset));
            let reference = Subject::from(node.original().r#ref());
            if let ValueNode::SQLUnary(_) = node {
                let operator = node
                    .original()
                    .operator(ast)
                    .ok_or_else(|| unrenderable("unary operator"))?;
                self.syntax(&format!("({operator}"), "unary_open", &reference)?;
            } else {
                self.syntax("CAST(", "anchor_open", &reference)?;
            }
        }
        // Python's role is the tag, None ("" here) for an untagged leaf such as a compiled NULL.
        let tag = parameters::tag_of(ast, leaf.original()).unwrap_or_default();
        match leaf {
            ValueNode::SQLParameter(parameter) => {
                let text = self.placeholder(parameter.r#use.server_index);
                self.emit(&text, "parameter", tag, &Subject::from(&parameter.site))?;
            }
            ValueNode::SQLNull(null) => {
                let token = parameters::literal_token(ast, leaf, self.family());
                self.emit(&token, "literal", tag, &Subject::from(&null.site))?;
            }
            ValueNode::SQLLiteral(literal) => {
                let token = parameters::literal_token(ast, leaf, self.family());
                self.emit(&token, "literal", tag, &Subject::from(&literal.site))?;
            }
            _ => return Err(unrenderable("constant leaf")),
        }
        for (node, start) in opened.into_iter().rev() {
            let reference = Subject::from(node.original().r#ref());
            match node {
                ValueNode::SQLUnary(_) => {
                    self.syntax(")", "unary_close", &reference)?;
                    self.enclose("unary", &reference, start);
                }
                ValueNode::SQLAnchor(anchor) => {
                    let suffix = parameters::anchor_suffix(&anchor.physical_type, None)?;
                    self.syntax(&suffix, "anchor_close", &reference)?;
                    self.enclose("anchor", &reference, start);
                }
                _ => return Err(unrenderable("constant wrapper")),
            }
        }
        Ok(())
    }

    /// py: line 358: CAST(<placeholder> AS <carrier>), the anchor a bound literal uses.
    pub fn parameter_read(&mut self, value: &SQLParameterRead) -> Raises<()> {
        let start = self.offset;
        let reference = Subject::from(value.original.r#ref());
        let opening = if value.physical_type == "my_uuid_bytes" {
            "UUID_TO_BIN("
        } else {
            "CAST("
        };
        self.syntax(opening, "anchor_open", &reference)?;
        let text = self.placeholder(value.r#use.server_index);
        // `value.original.parameter.tag`: a plan parameter read or a window argument.
        let tag = match &value.original {
            Original::Expression(E::ProjectSQLParameterRead(read)) => read.parameter.tag.clone(),
            Original::Compiled(
                pietto_plan::_project::project_sql_plan_expressions::CompiledPlanValue::CompiledParameterRead(read),
            ) => read.parameter.tag.clone(),
            Original::WindowArgument(argument) => argument
                .parameter.as_ref().ok_or_else(|| unrenderable("window parameter"))?.tag.clone(),
            _ => return Err(unrenderable("parameter read")),
        };
        self.emit(&text, "parameter", &tag, &reference)?;
        let storage = &value.realization.storage;
        // Python indexes `storage["precision"]`/`["scale"]` only for a Decimal carrier.
        let decimal = storage
            .get("precision")
            .and_then(rows::int_of)
            .zip(storage.get("scale").and_then(rows::int_of));
        let suffix = parameters::anchor_suffix(&value.physical_type, decimal)?;
        self.syntax(&suffix, "anchor_close", &reference)?;
        self.enclose("anchor", &reference, start);
        Ok(())
    }

    fn compares(&self, value: &SQLBlockRead) -> bool {
        (self.compared.iter()).any(|read| std::ptr::eq(&**read, value))
    }

    /// A read of a CTE unit: its name, or the unit's own SQL where the statement reads a copy.
    fn unit_read(&mut self, unit: &Unit, role: &str, subject: &Subject) -> Raises<()> {
        if self.copied.contains(unit) {
            let block = unit_subject(unit)?;
            self.syntax("(", "copy_open", &block)?;
            let outer = std::mem::replace(&mut self.outer, self.nullable.contains(unit));
            let compared = std::mem::take(&mut self.compared);
            _unit_select(self, unit)?;
            (self.outer, self.compared) = (outer, compared);
            // MySQL pushes a reader's condition into no relation with a LIMIT, as into none that
            // two reads share, so the copy keeps the shared relation's plan: r5/limit1.json.
            if !(self.stored.contains(unit) || matches!(unit, Unit::Result(u) if u.limit.is_some()))
            {
                self.syntax(" LIMIT 18446744073709551615", "copy_limit", &block)?;
            }
            return self.syntax(")", "copy_close", &block);
        }
        let symbol = unit
            .symbol()
            .ok_or_else(|| unrenderable("named producer"))?;
        self.identifier(&symbol.name, role, subject)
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

    /// py: line 379: `EXISTS (SELECT 1 FROM <producer> AS <alias>)`, `(EXISTS (...) = 1)` when
    /// `compared`, or, for a scalar read, `(SELECT <alias>.<column> FROM <producer> AS <alias>)`.
    pub fn block_read(&mut self, value: &SQLBlockRead, alias: &str) -> Raises<()> {
        if matches!(value.kind.as_str(), "in" | "not_in") {
            return self.block_membership(value, alias);
        }
        let start = self.offset;
        let reference = Subject::from(value.original.original_ref());
        let target = &value.target;
        let kind = value.kind.as_str();
        let use_ref = Subject::from(&target.r#use.r#ref());
        let compared = self.compares(value);
        if kind == "scalar" {
            let (name, _) = value
                .column
                .and_then(|at| rows::block_column(target, at))
                .ok_or_else(|| unrenderable("scalar read"))?;
            self.syntax("(", "scalar_open", &reference)?;
            self.syntax("SELECT ", "scalar_select", &reference)?;
            self.identifier(&target.symbol.name, "scalar_scope", &use_ref)?;
            self.syntax(".", "scalar_column_qualifier", &reference)?;
            self.identifier(&name, "scalar_column", &reference)?;
        } else if kind == "exists" {
            let open = if compared { "(EXISTS (" } else { "EXISTS (" };
            self.syntax(open, "exists_open", &reference)?;
            self.syntax("SELECT ", "exists_select", &reference)?;
            self.emit(SENTINEL, "literal", "exists_sentinel", &reference)?;
        } else {
            return Err(unrenderable("block read kind"));
        }
        self.syntax(" FROM ", &format!("{kind}_from"), &reference)?;
        self.block_producer(target, kind, &use_ref)?;
        if let Some(predicate) = &value.predicate {
            self.syntax(" WHERE ", "exists_where", &reference)?;
            self.scalar(predicate, alias)?;
        }
        let close = if compared { ") = 1)" } else { ")" };
        self.syntax(close, &format!("{kind}_close"), &reference)?;
        self.enclose(kind, &reference, start);
        Ok(())
    }

    /// A read names a table, a correlated inline body, or a CTE. The caller
    /// owns the FROM token and any column or predicate around this relation.
    fn block_producer(
        &mut self,
        target: &SQLBlockTarget,
        kind: &str,
        use_ref: &Subject,
    ) -> Raises<()> {
        match (&target.source, &target.producer) {
            (Some(source), Producer::Source(bound)) => {
                let relation = Subject::from(&source.r#ref());
                self.identifier(&bound.namespace, &format!("{kind}_namespace"), &relation)?;
                self.syntax(".", &format!("{kind}_qualifier"), &relation)?;
                self.identifier(&bound.name, &format!("{kind}_relation"), &relation)?;
            }
            (None, Producer::Unit(unit)) if inline_body(unit) => {
                // A capturing let is the derived relation of its own read.
                let producer = unit_subject(unit)?;
                self.syntax("(", "inline_open", &producer)?;
                let outer = std::mem::take(&mut self.outer);
                _unit_select(self, unit)?;
                self.outer = outer;
                self.syntax(")", "inline_close", &producer)?;
            }
            (None, Producer::Unit(unit)) => {
                let producer = unit_subject(unit)?;
                self.unit_read(unit, &format!("{kind}_reference"), &producer)?;
            }
            _ => return Err(unrenderable("block producer")),
        }
        self.syntax(" AS ", &format!("{kind}_alias"), use_ref)?;
        self.identifier(&target.symbol.name, &format!("{kind}_scope"), use_ref)?;
        match &target.producer {
            Producer::Unit(unit) if target.source.is_none() && !inline_body(unit) => {
                self.copy_columns(unit)
            }
            _ => Ok(()),
        }
    }

    fn membership_column(
        target: &SQLBlockTarget,
        guarded: bool,
    ) -> Raises<(String, &'static str, Subject)> {
        let (name, _) =
            rows::block_read_column(target).ok_or_else(|| unrenderable("membership read"))?;
        let (role, subject) = match (&target.source, &target.producer) {
            (Some(source), Producer::Source(_)) => {
                ("in_source_column", Subject::from(&source.r#ref()))
            }
            (None, Producer::Unit(unit)) if inline_body(unit) && !guarded => {
                ("in_column", Subject::from(&unit_column(unit, 0).terminal))
            }
            (None, Producer::Unit(unit)) if !inline_body(unit) => {
                let [column] = unit.cte_columns() else {
                    return Err(unrenderable("membership column"));
                };
                ("in_column", Subject::from(&column.binding))
            }
            _ => return Err(unrenderable("membership producer")),
        };
        Ok((name, role, subject))
    }

    /// py: line 424: `(<v> [NOT] IN (SELECT <e>.<c> FROM <producer> AS <e>))`, in `(... = 1)` when
    /// `compared`; the producer is a top-level CTE, a qualified source or a capturing let's
    /// inline chain.
    pub fn block_membership(&mut self, value: &SQLBlockRead, alias: &str) -> Raises<()> {
        if matches!(self.request, WriterRequest::Project(request) if value.guarded(request)) {
            return self.guarded_not_in(value, alias);
        }
        let start = self.offset;
        let reference = Subject::from(value.original.original_ref());
        let target = &value.target;
        let (name, role, subject) = Self::membership_column(target, false)?;
        let [operand] = value.operands.as_slice() else {
            return Err(Raised::value_error("unrenderable membership read"));
        };
        let use_ref = Subject::from(&target.r#use.r#ref());
        let compared = self.compares(value);
        self.syntax(if compared { "((" } else { "(" }, "in_open", &reference)?;
        self.scalar(operand, alias)?;
        let operator = if value.kind == "not_in" {
            " NOT IN ("
        } else {
            " IN ("
        };
        self.syntax(operator, "in_operator", &reference)?;
        self.syntax("SELECT ", "in_select", &reference)?;
        self.identifier(&target.symbol.name, "in_column_scope", &use_ref)?;
        self.syntax(".", "in_column_qualifier", &use_ref)?;
        self.identifier(&name, role, &subject)?;
        self.syntax(" FROM ", "in_from", &reference)?;
        self.block_producer(target, "in", &use_ref)?;
        let close = if compared { ")) = 1)" } else { "))" };
        self.syntax(close, "in_close", &reference)?;
        self.enclose("relation_membership", &reference, start);
        Ok(())
    }

    /// Phase88 88A R1 (`docs/language.md`, Rewrite rules): a rewritten `v NOT IN r` as
    /// `(NOT EXISTS (SELECT 1 FROM <producer> AS <e> WHERE <e>.<c> = <v>) AND NOT EXISTS (SELECT 1
    /// FROM <producer> AS <e> WHERE <e>.<c> IS NULL) AND (<v> IS NOT NULL OR NOT EXISTS (SELECT 1
    /// FROM <producer> AS <e>)))`, each read over the producer's own CTE or source.
    pub fn guarded_not_in(&mut self, value: &SQLBlockRead, alias: &str) -> Raises<()> {
        let start = self.offset;
        let reference = Subject::from(value.original.original_ref());
        let [operand] = value.operands.as_slice() else {
            return Err(Raised::value_error("unrenderable guarded membership read"));
        };
        // Resolve the one eligible column once. Each of the three reads
        // still owns its events, in SQL order.
        let target = &value.target;
        let use_ref = Subject::from(&target.r#use.r#ref());
        let (name, role, subject) = Self::membership_column(target, true)?;
        let read = |w: &mut Self, column: bool| -> Raises<()> {
            w.emit(SENTINEL, "literal", "not_in_sentinel", &reference)?;
            w.syntax(" FROM ", "not_in_from", &reference)?;
            w.block_producer(target, "in", &use_ref)?;
            if column {
                w.syntax(" WHERE ", "not_in_where", &reference)?;
                w.identifier(&target.symbol.name, "in_column_scope", &use_ref)?;
                w.syntax(".", "in_column_qualifier", &use_ref)?;
                w.identifier(&name, role, &subject)?;
            }
            Ok(())
        };
        self.syntax("(NOT EXISTS (SELECT ", "not_in_match_open", &reference)?;
        read(self, true)?;
        self.syntax(" = ", "not_in_match_equal", &reference)?;
        self.scalar(operand, alias)?;
        self.syntax(") AND NOT EXISTS (SELECT ", "not_in_null_open", &reference)?;
        read(self, true)?;
        self.syntax(" IS NULL) AND (", "not_in_null_close", &reference)?;
        self.scalar(operand, alias)?;
        self.syntax(
            " IS NOT NULL OR NOT EXISTS (SELECT ",
            "not_in_empty_open",
            &reference,
        )?;
        read(self, false)?;
        self.syntax(")))", "not_in_close", &reference)?;
        self.enclose("relation_membership", &reference, start);
        Ok(())
    }

    /// Cast a typed NULL or the first operand of a widened operation to the
    /// target's signed integer type.
    pub fn operand(&mut self, value: &SQLOperation, position: usize, alias: &str) -> Raises<()> {
        let operand = value
            .operands
            .get(position)
            .ok_or_else(|| unrenderable("operand"))?;
        if rows::null_cast(value, position) {
            let start = self.offset;
            let reference = Subject::from(value.original.original_ref());
            self.syntax("CAST(", "null_cast_open", &reference)?;
            self.scalar(operand, alias)?;
            let close = rows::null_cast_close(self.family());
            self.syntax(&close, "null_cast_close", &reference)?;
            self.enclose("null_cast", &reference, start);
            return Ok(());
        }
        if position != 0 || !rows::int8_widened(self.ast, self.family(), value) {
            return self.scalar(operand, alias);
        }
        let start = self.offset;
        let reference = Subject::from(value.original.original_ref());
        let (open, close, role, suffix) = if self.family() == "mysql" {
            ("cast_open", "cast_close", "cast", " AS SIGNED)")
        } else {
            (
                "int8_widen_open",
                "int8_widen_close",
                "int8_widen",
                rows::INT8_WIDEN[1],
            )
        };
        self.syntax(rows::INT8_WIDEN[0], open, &reference)?;
        self.scalar(operand, alias)?;
        self.syntax(suffix, close, &reference)?;
        self.enclose(role, &reference, start);
        Ok(())
    }

    /// py: line 498: one list operation of its row (S06).
    pub fn list_operation(&mut self, value: &Arc<SQLListOperation>, alias: &str) -> Raises<()> {
        let start = self.offset;
        let reference = Subject::from(value.original.original_ref());
        let read = &value.read;
        let port = Subject::from(&value.port);
        let scope = read
            .scope
            .as_ref()
            .map_or(alias, |symbol| symbol.name.as_str());
        let count = |w: &mut Self| -> Raises<()> {
            w.identifier(scope, "list_scope", &port)?;
            w.syntax(".", "qualifier", &reference)?;
            w.identifier(&read.count, "list_count", &port)
        };
        if value.operation == "len" && value.operands.is_empty() {
            count(self)?;
            self.enclose("list_operation", &reference, start);
            return Ok(());
        }
        self.syntax("CASE WHEN ", "list_open", &reference)?;
        count(self)?;
        self.syntax(" IS NULL THEN NULL ELSE ", "list_present", &reference)?;
        let (summed, test) = match (value.operation.as_str(), value.operands.as_slice()) {
            ("sum", [term]) => (Some(term), None),
            ("sum", [term, test]) => (Some(term), Some(test)),
            ("any", [test]) => (None, Some(test)),
            _ => return Err(unrenderable("list operation")),
        };
        if let Some(summed) = summed {
            self.syntax(
                "COALESCE((SELECT CAST(SUM(CAST(",
                "list_sum_open",
                &reference,
            )?;
            self.scalar(summed, alias)?;
            self.syntax(
                " AS pg_catalog.int8)) AS pg_catalog.int8)",
                "list_sum_cast",
                &reference,
            )?;
        } else {
            self.syntax("EXISTS (SELECT 1", "list_any_open", &reference)?;
        }
        self.syntax(" FROM ROWS FROM (", "list_rows_open", &reference)?;
        for (index, array) in read.arrays.iter().enumerate() {
            if index > 0 {
                self.syntax(", ", "separator", &reference)?;
            }
            self.syntax(
                &format!("{}(", rows::LIST_FUNCTION),
                "list_function",
                &reference,
            )?;
            self.identifier(scope, "list_scope", &port)?;
            self.syntax(".", "qualifier", &reference)?;
            self.identifier(array, "list_array", &port)?;
            self.syntax(")", "list_function_close", &reference)?;
        }
        self.syntax(") AS ", "list_alias", &reference)?;
        let symbol = value
            .symbol
            .as_ref()
            .ok_or_else(|| unrenderable("list row alias"))?;
        self.identifier(&symbol.name, "list_rows_scope", &reference)?;
        self.syntax(" (", "list_columns_open", &reference)?;
        // The column names are ordinal. Resolve the collected terminals once,
        // in order, rather than cloning the entire list for each column.
        let group =
            collecting::original_group(&read.group).ok_or_else(|| unrenderable("list group"))?;
        let children = group.collect.child_refs();
        if children.len() != read.arrays.len()
            || group.lateral.target.named_width() != Some(children.len())
        {
            return Err(unrenderable("list column count"));
        }
        for (index, child) in children.iter().enumerate() {
            if index > 0 {
                self.syntax(", ", "separator", &reference)?;
            }
            self.identifier(&format!("c{index}"), "list_column", &Subject::from(child))?;
        }
        self.syntax(")", "list_columns_close", &reference)?;
        if let Some(test) = test {
            self.syntax(" WHERE ", "list_where", &reference)?;
            self.scalar(test, alias)?;
        }
        let close = if value.operation == "sum" {
            "), 0) END"
        } else {
            ") END"
        };
        self.syntax(close, "list_close", &reference)?;
        self.enclose("list_operation", &reference, start);
        Ok(())
    }

    /// `_ClockWriter.scalar` of a `now()` read: the one statement-time parameter.
    fn clock_read(&mut self, operation: &SQLOperation, index: i64) -> Raises<()> {
        let start = self.offset;
        let reference = Subject::from(operation.original.original_ref());
        self.syntax(&format!("CAST(${index}"), "scalar_call_open", &reference)?;
        let suffix = parameters::anchor_suffix("pg_timestamp", None)?;
        self.syntax(&suffix, "scalar_call_close", &reference)?;
        self.enclose("scalar_call", &reference, start);
        self.clock_reads += 1;
        Ok(())
    }

    /// The condition of an ON or a WHERE.
    fn condition(&mut self, value: &RowValue, alias: &str) -> Raises<()> {
        if self.family() == "mysql" {
            // Beside a semijoin of a test that reads no outer row, MySQL 8.4 loses the
            // conditions of other semijoins.
            let outer = self.outer;
            let tests = semijoins(self.ast, value, false).into_iter();
            let tests = tests.filter(|(read, semijoin)| outer || *semijoin && uncorrelated(read));
            (self.compared).extend(tests.map(|(read, _)| read));
        }
        self.scalar(value, alias)
    }

    /// py: line 563: one admitted tree; a reference with its own scope reads that relation.
    pub fn scalar(&mut self, value: &RowValue, alias: &str) -> Raises<()> {
        if let Some(index) = self.clock_index
            && let RowValue::SQLOperation(operation) = value
            && now(value)
        {
            return self.clock_read(operation, index);
        }
        let start = self.offset;
        let value = match value {
            RowValue::SQLBlockRead(read) => return self.block_read(read, alias),
            RowValue::SQLListOperation(operation) => return self.list_operation(operation, alias),
            RowValue::SQLCapturedReference(captured) => {
                let reference = Subject::from(captured.original.original_ref());
                self.identifier(
                    &captured.scope.name,
                    "capture_scope",
                    &Subject::from(&captured.capture.r#ref()),
                )?;
                self.syntax(".", "capture_qualifier", &reference)?;
                self.identifier(
                    &captured.column.name,
                    "capture_column",
                    &Subject::from(&captured.column.terminal),
                )?;
                self.enclose("capture", &reference, start);
                return Ok(());
            }
            RowValue::SQLStageReference(stage) => {
                let reference = Subject::from(stage.original.original_ref());
                let scope = stage
                    .scope
                    .as_ref()
                    .map_or(alias, |symbol| symbol.name.as_str());
                self.identifier(scope, "value_scope", &Subject::from(&stage.port))?;
                self.syntax(".", "value_qualifier", &reference)?;
                self.identifier(
                    &stage.column.name,
                    "value_column",
                    &Subject::from(&stage.column.terminal),
                )?;
                self.enclose("reference", &reference, start);
                return Ok(());
            }
            RowValue::SQLParameterRead(read) => return self.parameter_read(read),
            RowValue::SQLNull(null) => return self.constant(&Constant::SQLNull(null.clone())),
            RowValue::SQLAnchor(anchor) => {
                return self.constant(&Constant::SQLAnchor(anchor.clone()));
            }
            RowValue::SQLUnary(unary) => return self.constant(&Constant::SQLUnary(unary.clone())),
            RowValue::SQLOperation(operation) => operation,
        };
        self.operation(value, alias, start)
    }

    /// `scalar` of one `SQLOperation`.
    fn operation(&mut self, value: &SQLOperation, alias: &str, start: i64) -> Raises<()> {
        let ast = self.ast;
        let family = self.family();
        let reference = Subject::from(value.original.original_ref());
        let operands = value.operands.as_slice();
        let tag = value.realization.tag.as_str();
        let (left, right) = match (value.kind.as_str(), operands) {
            ("sign", [_]) => {
                let operator = value
                    .original
                    .operator(ast)
                    .ok_or_else(|| unrenderable("operator"))?;
                self.syntax(&format!("({operator}"), "unary_open", &reference)?;
                self.operand(value, 0, alias)?;
                self.syntax(")", "unary_close", &reference)?;
                self.enclose("unary", &reference, start);
                return Ok(());
            }
            ("not", [operand]) => {
                self.syntax("(NOT ", "not_open", &reference)?;
                self.scalar(operand, alias)?;
                self.syntax(")", "not_close", &reference)?;
                self.enclose("not", &reference, start);
                return Ok(());
            }
            ("null_test", [operand]) => {
                self.syntax("(", "is_null_open", &reference)?;
                self.scalar(operand, alias)?;
                let test = if value.original.negated(ast) {
                    " IS NOT NULL"
                } else {
                    " IS NULL"
                };
                self.syntax(test, "is_null_test", &reference)?;
                self.syntax(")", "is_null_close", &reference)?;
                self.enclose("is_null", &reference, start);
                return Ok(());
            }
            ("between", [operand, low, high]) => {
                // PostgreSQL takes a COLLATE in the lower bound only inside parentheses.
                let collated = match low {
                    RowValue::SQLAnchor(anchor) => anchor.physical_type == "pg_text",
                    RowValue::SQLParameterRead(read) => read.physical_type == "pg_text",
                    _ => false,
                };
                let (open, close) = if collated {
                    (" BETWEEN (", ") AND ")
                } else {
                    (" BETWEEN ", " AND ")
                };
                self.syntax("(", "between_open", &reference)?;
                self.scalar(operand, alias)?;
                self.syntax(open, "between_operator", &reference)?;
                self.scalar(low, alias)?;
                self.syntax(close, "between_separator", &reference)?;
                self.scalar(high, alias)?;
                self.syntax(")", "between_close", &reference)?;
                self.enclose("between", &reference, start);
                return Ok(());
            }
            ("scalar_call", _) => return self.scalar_call(value, alias, start),
            ("conditional", [yes, test, no]) => {
                self.syntax("(CASE WHEN ", "conditional_open", &reference)?;
                self.scalar(test, alias)?;
                self.syntax(" THEN ", "conditional_then", &reference)?;
                self.scalar(yes, alias)?;
                self.syntax(" ELSE ", "conditional_else", &reference)?;
                self.scalar(no, alias)?;
                self.syntax(" END)", "conditional_close", &reference)?;
                self.enclose("conditional", &reference, start);
                return Ok(());
            }
            ("membership", [operand, rest @ ..]) => {
                let negated = value.original.negated(ast);
                if rest.is_empty() {
                    let constant = if negated { "TRUE" } else { "FALSE" };
                    self.syntax(constant, "membership_constant", &reference)?;
                } else {
                    self.syntax("(", "membership_open", &reference)?;
                    self.scalar(operand, alias)?;
                    let operator = if negated { " NOT IN (" } else { " IN (" };
                    self.syntax(operator, "membership_operator", &reference)?;
                    for (position, operand) in rest.iter().enumerate() {
                        if position > 0 {
                            self.syntax(", ", "membership_separator", &reference)?;
                        }
                        self.scalar(operand, alias)?;
                    }
                    self.syntax("))", "membership_close", &reference)?;
                }
                self.enclose("membership", &reference, start);
                return Ok(());
            }
            ("cast", [operand]) => {
                let physical = match (tag, family) {
                    ("Float", "postgres") => "pg_catalog.float8",
                    ("Float", _) => "DOUBLE",
                    _ => "pg_catalog.text",
                };
                let text = tag == "Text";
                self.syntax(
                    if text { "(CAST(" } else { "CAST(" },
                    "cast_open",
                    &reference,
                )?;
                self.scalar(operand, alias)?;
                let close = if text {
                    format!(" AS {physical}) COLLATE \"C\")")
                } else {
                    format!(" AS {physical})")
                };
                self.syntax(&close, "cast_close", &reference)?;
                self.enclose("cast", &reference, start);
                return Ok(());
            }
            ("logical" | "arithmetic" | "comparison", [left, right]) => (left, right),
            _ => return Err(unrenderable("operation")),
        };
        let operator = value
            .original
            .operator(ast)
            .ok_or_else(|| unrenderable("operator"))?;
        if value.kind == "comparison" && matches!(operator, "like" | "not like") {
            self.syntax("(", "comparison_open", &reference)?;
            self.scalar(left, alias)?;
            let token = operator_token(value, operator).ok_or_else(|| unrenderable("operator"))?;
            self.syntax(&token, "comparison_operator", &reference)?;
            self.scalar(right, alias)?;
            self.syntax(" ESCAPE '!'", "comparison_escape", &reference)?;
            self.syntax(")", "comparison_close", &reference)?;
            self.enclose("comparison", &reference, start);
            return Ok(());
        }
        // S15: a MySQL cell is the plain `(l % r)`.
        if value.kind == "arithmetic" && operator == "%" && tag == "Float" && family == "postgres" {
            use pietto_observe::_project::project_sql_emission_portable_schema::FLOAT_REMAINDER_TOKENS as T;
            self.syntax(T[0], "float_remainder_open", &reference)?;
            self.scalar(left, alias)?;
            self.syntax(T[1], "float_remainder_between", &reference)?;
            self.scalar(right, alias)?;
            self.syntax(T[2], "float_remainder_close", &reference)?;
            self.enclose("binary", &reference, start);
            return Ok(());
        }
        if family == "postgres" && value.kind == "arithmetic" && tag == "Decimal" && {
            let realizations: Vec<_> = operands
                .iter()
                .map(|o| rows::realization_of(ast, o, "postgres"))
                .collect();
            let mut scales: Vec<Option<&pyvalue::json::Value>> = Vec::new();
            for realization in &realizations {
                let scale = realization.storage.get("scale");
                if !scales.contains(&scale) {
                    scales.push(scale);
                }
            }
            let mut tags: Vec<&str> = realizations.iter().map(|r| r.tag.as_str()).collect();
            tags.sort_unstable();
            tags.dedup();
            matches!(operator, "+" | "-") && scales.len() > 1 || tags == ["Decimal", "Int"]
        } {
            let storage = &value.realization.storage;
            let precision = storage.get("precision").and_then(rows::int_of);
            let scale = storage.get("scale").and_then(rows::int_of);
            let (Some(precision), Some(scale), true) =
                (precision, scale, matches!(operator, "+" | "-" | "*"))
            else {
                return Err(Raised::value_error("unrenderable Decimal arithmetic"));
            };
            self.syntax("CAST((", "decimal_arithmetic_open", &reference)?;
            self.operand(value, 0, alias)?;
            let token = operator_token(value, operator).ok_or_else(|| unrenderable("operator"))?;
            self.syntax(&token, "arithmetic_operator", &reference)?;
            self.operand(value, 1, alias)?;
            self.syntax(
                &format!(") AS pg_catalog.numeric({precision}, {scale}))"),
                "decimal_arithmetic_close",
                &reference,
            )?;
            self.enclose("binary", &reference, start);
            return Ok(());
        }
        if rows::mysql_guarded_product(ast, family, value) {
            // MC.05: the operands x, y, x, y, x, y between the guard's tokens.
            for (position, pair) in rows::MYSQL_PRODUCT_GUARD.iter().enumerate() {
                if position > 0 {
                    self.operand(value, (position - 1) % 2, alias)?;
                }
                self.syntax(pair[1], pair[0], &reference)?;
            }
            self.enclose("binary", &reference, start);
            return Ok(());
        }
        let roles = OPERATORS
            .iter()
            .find(|(kind, _)| *kind == value.kind)
            .map(|(_, roles)| *roles)
            .ok_or_else(|| unrenderable("operation"))?;
        self.syntax("(", roles[0], &reference)?;
        self.operand(value, 0, alias)?;
        let token = operator_token(value, operator).ok_or_else(|| unrenderable("operator"))?;
        self.syntax(&token, roles[1], &reference)?;
        self.operand(value, 1, alias)?;
        self.syntax(")", roles[2], &reference)?;
        self.enclose(roles[3], &reference, start);
        Ok(())
    }

    /// `scalar` of one scalar call.
    fn scalar_call(&mut self, value: &SQLOperation, alias: &str, start: i64) -> Raises<()> {
        let family = self.family();
        let reference = Subject::from(value.original.original_ref());
        let operands = &value.operands;
        let tag = value.realization.tag.as_str();
        let name = value
            .original
            .callee_name()
            .ok_or_else(|| unrenderable("scalar call"))?;
        if !matches!(family, "postgres" | "mysql") {
            return Err(unrenderable("scalar call"));
        }
        let spelling = call_spelling(family, name);
        let postgres = family == "postgres";
        match name {
            "now" => {
                let opening = match family {
                    "postgres" => "(statement_timestamp() AT TIME ZONE 'UTC'",
                    "mysql" => "UTC_TIMESTAMP(6",
                    _ => return Err(unrenderable("scalar call")),
                };
                if !operands.is_empty() {
                    return Err(unrenderable("scalar call"));
                }
                self.syntax(opening, "scalar_call_open", &reference)?;
                self.syntax(")", "scalar_call_close", &reference)?;
            }
            "round" if family == "mysql" && tag == "Decimal" && matches!(operands.len(), 1 | 2) => {
                // MySQL infers a different scale when digits is a placeholder.
                // Anchor the exact static width after rounding in both policies.
                let (p, s) = rows::_decimal_parameters(family, &value.realization)
                    .ok_or_else(|| unrenderable("Decimal round"))?;
                self.syntax("CAST(ROUND(", "scalar_call_open", &reference)?;
                self.scalar(&operands[0], alias)?;
                if operands.len() == 2 {
                    self.syntax(", ", "scalar_call_separator", &reference)?;
                    self.scalar(&operands[1], alias)?;
                }
                self.syntax(
                    &format!(") AS DECIMAL({p},{s}))"),
                    "scalar_call_close",
                    &reference,
                )?;
            }
            "round" if family == "mysql" && tag == "Float" && operands.len() == 1 => {
                // ROUND(DOUBLE) can take ties to even. Truncate first so
                // the fractional comparison uses the exact input value.
                for (part, role) in [
                    ("(CASE WHEN ABS(", "scalar_call_open"),
                    (" - TRUNCATE(", "scalar_call_separator"),
                    (", 0)) >= 0.5 THEN TRUNCATE(", "scalar_call_separator"),
                    (", 0) + CASE WHEN ", "scalar_call_separator"),
                    (
                        " < 0 THEN -1.0 ELSE 1.0 END ELSE TRUNCATE(",
                        "scalar_call_separator",
                    ),
                ] {
                    self.syntax(part, role, &reference)?;
                    self.scalar(&operands[0], alias)?;
                }
                self.syntax(", 0) END)", "scalar_call_close", &reference)?;
            }
            "round" => {
                if !postgres {
                    return Err(unrenderable("scalar call"));
                }
                match (operands.len(), tag) {
                    (2, _) => {
                        self.syntax("round(", "scalar_call_open", &reference)?;
                        self.scalar(&operands[0], alias)?;
                        self.syntax(", CAST(", "scalar_call_separator", &reference)?;
                        self.scalar(&operands[1], alias)?;
                        self.syntax(" AS pg_catalog.int4))", "scalar_call_close", &reference)?;
                    }
                    (1, "Decimal") => {
                        self.syntax("round(", "scalar_call_open", &reference)?;
                        self.scalar(&operands[0], alias)?;
                        self.syntax(")", "scalar_call_close", &reference)?;
                    }
                    (1, "Float") => {
                        let texts = [
                            ("(CASE WHEN abs((", "scalar_call_open"),
                            (") - trunc(", "scalar_call_separator"),
                            (") ) >= 0.5 THEN trunc(", "scalar_call_separator"),
                            (" ) + (CASE WHEN ", "scalar_call_separator"),
                            (
                                " < 0 THEN -1.0 ELSE 1.0 END) ELSE trunc(",
                                "scalar_call_separator",
                            ),
                        ];
                        for (text, role) in texts {
                            self.syntax(text, role, &reference)?;
                            self.scalar(&operands[0], alias)?;
                        }
                        self.syntax(" ) END)", "scalar_call_close", &reference)?;
                    }
                    _ => return Err(unrenderable("scalar call")),
                }
            }
            "lpad" | "add_months" => {
                // The text before each operand, which these positions name, then the closing
                // text. PostgreSQL lpad() truncates a longer text; lpad never does.
                let (mut texts, positions): (&[&str], &[usize]) = if name == "lpad" {
                    (
                        &[
                            "(CASE WHEN length(",
                            ") >= ",
                            " THEN ",
                            " ELSE lpad(",
                            ", CAST(",
                            " AS pg_catalog.int4), ",
                            ") END)",
                        ],
                        &[0, 1, 0, 0, 1, 2],
                    )
                } else {
                    (
                        &[
                            "CAST((",
                            " + make_interval(months => CAST(",
                            " AS pg_catalog.int4))) AS date)",
                        ],
                        &[0, 1],
                    )
                };
                if family == "mysql" && name == "lpad" {
                    // MySQL LPAD() cuts a longer text too; its width takes no int4 cast.
                    texts = &[
                        "CASE WHEN CHAR_LENGTH(",
                        ") >= ",
                        " THEN ",
                        " ELSE LPAD(",
                        ", ",
                        ", ",
                        ") END",
                    ];
                } else if family == "mysql" && name == "add_months" {
                    texts = &["DATE_ADD(", ", INTERVAL ", " MONTH)"];
                } else if !postgres {
                    return Err(unrenderable("scalar call"));
                }
                if operands.len() != if name == "lpad" { 3 } else { 2 } {
                    return Err(unrenderable("scalar call"));
                }
                for (index, text) in texts.iter().enumerate() {
                    let role = if index == 0 {
                        "scalar_call_open"
                    } else if index == positions.len() {
                        "scalar_call_close"
                    } else {
                        "scalar_call_separator"
                    };
                    self.syntax(text, role, &reference)?;
                    if let Some(&position) = positions.get(index) {
                        self.scalar(
                            operands
                                .get(position)
                                .ok_or_else(|| unrenderable("scalar call"))?,
                            alias,
                        )?;
                    }
                }
            }
            "date_trunc" if family == "mysql" && operands.len() == 2 => {
                let literal = rows::_static_literal_value(self.ast, &operands[0]);
                let (unit, format) = rows::mysql_truncation_format(&literal)
                    .ok_or_else(|| unrenderable("scalar call"))?;
                let target = if tag == "Date" { "DATE" } else { "DATETIME(6)" };
                self.syntax("CASE ", "scalar_call_open", &reference)?;
                self.scalar(&operands[0], alias)?;
                self.syntax(
                    &format!(" WHEN '{unit}' THEN CAST(DATE_FORMAT("),
                    "scalar_call_separator",
                    &reference,
                )?;
                self.scalar(&operands[1], alias)?;
                self.syntax(
                    &format!(", '{format}') AS {target}) END"),
                    "scalar_call_close",
                    &reference,
                )?;
            }
            "date_trunc" => {
                if !postgres || operands.len() != 2 {
                    return Err(unrenderable("scalar call"));
                }
                let date = tag == "Date";
                let opening = if date {
                    "CAST(date_trunc("
                } else {
                    "date_trunc("
                };
                self.syntax(opening, "scalar_call_open", &reference)?;
                self.scalar(&operands[0], alias)?;
                let between = if date { ", CAST(" } else { ", " };
                self.syntax(between, "scalar_call_separator", &reference)?;
                self.scalar(&operands[1], alias)?;
                let close = if date { " AS timestamp))" } else { ")" };
                self.syntax(close, "scalar_call_close", &reference)?;
                if date {
                    self.syntax(" AS date)", "scalar_call_close", &reference)?;
                }
            }
            "substr" => {
                let [text, start, length] = operands.as_slice() else {
                    return Err(unrenderable("scalar call"));
                };
                let opening = if postgres { "substring(" } else { "SUBSTRING(" };
                self.syntax(opening, "scalar_call_open", &reference)?;
                self.scalar(text, alias)?;
                for (operand, separator) in [(start, " FROM "), (length, " FOR ")] {
                    self.syntax(
                        if postgres { separator } else { ", " },
                        "scalar_call_separator",
                        &reference,
                    )?;
                    if postgres {
                        self.syntax("CAST(", "scalar_call_index_cast_open", &reference)?;
                    }
                    self.scalar(operand, alias)?;
                    if postgres {
                        self.syntax(
                            " AS pg_catalog.int4)",
                            "scalar_call_index_cast_close",
                            &reference,
                        )?;
                    }
                }
                self.syntax(")", "scalar_call_close", &reference)?;
            }
            "len" => {
                let [text] = operands.as_slice() else {
                    return Err(unrenderable("scalar call"));
                };
                let spelling = spelling.ok_or_else(|| unrenderable("length"))?;
                self.syntax(&format!("CAST({spelling}("), "scalar_call_open", &reference)?;
                self.scalar(text, alias)?;
                let cast = if postgres {
                    "pg_catalog.int8"
                } else {
                    "SIGNED"
                };
                self.syntax(&format!(") AS {cast})"), "scalar_call_close", &reference)?;
            }
            "date_of" => {
                let [date] = operands.as_slice() else {
                    return Err(unrenderable("scalar call"));
                };
                if postgres {
                    self.syntax("CAST(", "scalar_call_open", &reference)?;
                    self.scalar(date, alias)?;
                    self.syntax(" AS date)", "scalar_call_close", &reference)?;
                } else {
                    self.syntax("DATE(", "scalar_call_open", &reference)?;
                    self.scalar(date, alias)?;
                    self.syntax(")", "scalar_call_close", &reference)?;
                }
            }
            "same_value" => {
                if operands.len() != 2 {
                    return Err(unrenderable("scalar call"));
                }
                self.syntax("(", "scalar_call_open", &reference)?;
                self.scalar(&operands[0], alias)?;
                let operator = if postgres {
                    " IS NOT DISTINCT FROM "
                } else {
                    " <=> "
                };
                self.syntax(operator, "scalar_call_separator", &reference)?;
                self.scalar(&operands[1], alias)?;
                self.syntax(")", "scalar_call_close", &reference)?;
            }
            "matches" => {
                let [value, pattern] = operands.as_slice() else {
                    return Err(unrenderable("scalar call"));
                };
                let (open, operator, close) = if postgres {
                    ("(", " ~ ", ")")
                } else {
                    ("REGEXP_LIKE(", ", ", ", 'c')")
                };
                self.syntax(open, "scalar_call_open", &reference)?;
                self.scalar(value, alias)?;
                self.syntax(operator, "scalar_call_separator", &reference)?;
                self.scalar(pattern, alias)?;
                self.syntax(close, "scalar_call_close", &reference)?;
            }
            "contains" | "starts_with" | "ends_with" => {
                if operands.len() != 2 {
                    return Err(unrenderable("scalar call"));
                }
                if name == "contains" {
                    let opening = if postgres { "(strpos(" } else { "(INSTR(" };
                    self.syntax(opening, "scalar_call_open", &reference)?;
                    self.scalar(&operands[0], alias)?;
                    self.syntax(", ", "scalar_call_separator", &reference)?;
                    self.scalar(&operands[1], alias)?;
                    self.syntax(") > 0)", "scalar_call_close", &reference)?;
                } else {
                    let mut function = if name == "starts_with" {
                        "left"
                    } else {
                        "right"
                    }
                    .to_owned();
                    if family == "mysql" {
                        function = function.to_uppercase();
                    }
                    self.syntax(&format!("({function}("), "scalar_call_open", &reference)?;
                    self.scalar(&operands[0], alias)?;
                    self.syntax(", ", "scalar_call_separator", &reference)?;
                    let length = if postgres { "length(" } else { "CHAR_LENGTH(" };
                    self.syntax(length, "scalar_call_nested_open", &reference)?;
                    self.scalar(&operands[1], alias)?;
                    self.syntax(")", "scalar_call_nested_close", &reference)?;
                    self.syntax(" ) = ", "scalar_call_operator", &reference)?;
                    self.scalar(&operands[1], alias)?;
                    self.syntax(")", "scalar_call_close", &reference)?;
                }
            }
            "sign" | "year" | "month" | "day" | "hour" | "minute" => {
                let [operand] = operands.as_slice() else {
                    return Err(unrenderable("scalar call"));
                };
                if postgres && name != "sign" {
                    self.syntax(
                        &format!("CAST(EXTRACT({} FROM ", name.to_uppercase()),
                        "scalar_call_open",
                        &reference,
                    )?;
                    self.scalar(operand, alias)?;
                    self.syntax(") AS pg_catalog.int8)", "scalar_call_close", &reference)?;
                } else {
                    let function = if family == "mysql" {
                        name.to_uppercase()
                    } else {
                        name.to_owned()
                    };
                    let cast = if postgres {
                        "pg_catalog.int8"
                    } else {
                        "SIGNED"
                    };
                    self.syntax(&format!("CAST({function}("), "scalar_call_open", &reference)?;
                    self.scalar(operand, alias)?;
                    self.syntax(&format!(") AS {cast})"), "scalar_call_close", &reference)?;
                }
            }
            _ => {
                let Some(spelling) = spelling.filter(|_| !operands.is_empty()) else {
                    return Err(unrenderable("scalar call"));
                };
                let (opening, closing) = if name == "concat" && family == "mysql" {
                    // CONCAT metadata depends on storage widths and literal bytes.
                    let Some(width) = value
                        .realization
                        .domain
                        .get("max_characters")
                        .and_then(rows::int_wide)
                        .filter(|w| (0..=16383).contains(w))
                    else {
                        return Err(unrenderable("scalar call"));
                    };
                    (
                        "CAST(CONCAT(".to_owned(),
                        format!(
                            ") AS CHAR({width}) CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin"
                        ),
                    )
                } else if name == "nullif" && family == "mysql" && tag == "Timestamp" {
                    // MySQL types this NULLIF as VARCHAR, and reads it as a number,
                    // losing digits, where a DATETIME is needed; cast its text.
                    (
                        "CAST(CAST(NULLIF(".to_owned(),
                        ") AS CHAR) AS DATETIME(6))".to_owned(),
                    )
                } else {
                    (format!("{spelling}("), ")".to_owned())
                };
                self.syntax(&opening, "scalar_call_open", &reference)?;
                let separator = if spelling.is_empty() { " || " } else { ", " };
                for position in 0..operands.len() {
                    if position > 0 {
                        self.syntax(separator, "scalar_call_separator", &reference)?;
                    }
                    self.operand(value, position, alias)?;
                }
                self.syntax(&closing, "scalar_call_close", &reference)?;
            }
        }
        self.enclose("scalar_call", &reference, start);
        Ok(())
    }

    /// Writes the tokens again with the spaces that keep MySQL from confusing the bound values.
    fn keep_values_apart(&mut self) -> Raises<()> {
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

/// py: `_project/project_sql_emission_rendering.py:1159`: a MySQL `first` or `last` (Phase77
/// S13): the value of the one row its ROW_NUMBER `rank` numbers 1,
/// MAX(CASE WHEN <rank> = 1 THEN x END).
pub fn _ranked_value(
    w: &mut _Writer<'_>,
    column: &AggregateValueColumn,
    alias: &str,
    rank: &str,
) -> Raises<()> {
    let reference = Subject::from(&column.aggregate.r#ref());
    let start = w.offset;
    w.syntax(
        &format!("{}(", column.spelling),
        "aggregate_open",
        &reference,
    )?;
    w.syntax("CASE WHEN ", "aggregate_rank_open", &reference)?;
    w.identifier(alias, "rank_scope", &reference)?;
    w.syntax(".", "aggregate_rank_qualifier", &reference)?;
    w.identifier(rank, "rank_column", &reference)?;
    w.syntax(" = 1 THEN ", "aggregate_rank_then", &reference)?;
    w.scalar(argument(column)?, alias)?;
    w.syntax(" END", "aggregate_rank_close", &reference)?;
    w.syntax(")", "aggregate_close", &reference)?;
    w.enclose("aggregate", &reference, start);
    Ok(())
}

fn aggregate_direction(function: &str, direction: &str) -> Raises<(String, String)> {
    if !matches!(direction, "asc" | "desc") {
        return Err(unrenderable("aggregate direction"));
    }
    Ok(grouping::rendered_direction(function, direction))
}

/// `column.argument` where Python reads it unchecked.
fn argument(column: &AggregateValueColumn) -> Raises<&RowValue> {
    column
        .argument
        .as_ref()
        .ok_or_else(|| unrenderable("aggregate argument"))
}

/// py: `_project/project_sql_emission_rendering.py:1176`: MySQL's ranked derived table
/// (Phase77 S13): the columns the aggregation reads, then one ROW_NUMBER per `first` or
/// `last` over its group's rows in its own order, over the body's own scan.
fn ranked_rows(
    w: &mut _Writer<'_>,
    body: &RowBody,
    alias: &str,
    stage: &AggregateStage,
    layout: &grouping::RankedLayout,
) -> Raises<()> {
    let reference = Subject::from(&stage.aggregation.r#ref());
    w.syntax(" FROM ", "from", &reference)?;
    w.syntax("(SELECT ", "rank_open", &reference)?;
    for (position, read) in layout.listed.iter().enumerate() {
        if position > 0 {
            w.syntax(", ", "rank_separator", &reference)?;
        }
        w.identifier(alias, "rank_carry_scope", &reference)?;
        w.syntax(".", "rank_carry_qualifier", &reference)?;
        w.identifier(
            &read.name,
            "rank_carry_column",
            &Subject::from(&read.terminal),
        )?;
    }
    for (column, name) in &layout.ranks {
        let subject = Subject::from(&column.aggregate.r#ref());
        w.syntax(", ", "rank_separator", &subject)?;
        w.syntax("ROW_NUMBER() OVER (", "aggregate_rank_window", &subject)?;
        if !stage.keys.is_empty() {
            w.syntax("PARTITION BY ", "aggregate_rank_partition", &subject)?;
            for (position, key) in stage.keys.iter().enumerate() {
                if position > 0 {
                    w.syntax(", ", "aggregate_rank_separator", &subject)?;
                }
                let StageKey::Key(key) = key else {
                    return Err(unrenderable("ranked key"));
                };
                w.identifier(alias, "rank_partition_scope", &subject)?;
                w.syntax(".", "aggregate_rank_partition_qualifier", &subject)?;
                w.identifier(
                    &key.read.name,
                    "rank_partition_column",
                    &Subject::from(&key.read.terminal),
                )?;
            }
            w.syntax(" ", "aggregate_rank_spec_separator", &subject)?;
        }
        w.syntax("ORDER BY ", "aggregate_rank_order", &subject)?;
        for (position, item) in column.order_by.iter().enumerate() {
            if position > 0 {
                w.syntax(", ", "aggregate_rank_separator", &subject)?;
            }
            w.scalar(&item.value, alias)?;
            let (text, role) = aggregate_direction(&column.function, &item.direction)?;
            w.syntax(&text, &role, &subject)?;
        }
        w.syntax(") AS ", "aggregate_rank_alias", &subject)?;
        w.identifier(name, "rank_label", &subject)?;
    }
    _scan_from(w, &body.scan, alias)?;
    w.syntax(") AS ", "rank_close", &reference)?;
    w.identifier(alias, "rank_scope", &reference)
}

/// `MYSQL_SUM_GUARD`'s tokens, `item` written before each but the first.
fn sum_guard(
    w: &mut _Writer<'_>,
    reference: &Subject,
    item: &mut dyn FnMut(&mut _Writer<'_>) -> Raises<()>,
) -> Raises<()> {
    for (position, pair) in grouping::MYSQL_SUM_GUARD.iter().enumerate() {
        if position > 0 {
            item(w)?;
        }
        w.syntax(pair[1], pair[0], reference)?;
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:1217`: one aggregate occurrence, its own
/// spelling over its own exact argument.
pub fn _aggregate_value(
    w: &mut _Writer<'_>,
    column: &AggregateValueColumn,
    alias: &str,
) -> Raises<()> {
    let family = w.family();
    let function = column.function.as_str();
    let reference = Subject::from(&column.aggregate.r#ref());
    let start = w.offset;
    // Python tests these casts for truth (`or column.argument_cast`).
    let set = |cast: &Option<String>| cast.as_deref().is_some_and(|c| !c.is_empty());
    if family == "mysql" && function == "filtered_sum" {
        // S03: COALESCE(the guarded SUM of CASE WHEN test THEN x END, 0).
        let test = match &column.delimiter {
            Some(test)
                if !column.distinct
                    && column.order_by.is_empty()
                    && !set(&column.argument_cast)
                    && !set(&column.result_cast) =>
            {
                test
            }
            _ => return Err(unrenderable("MySQL conditional sum")),
        };
        w.syntax("COALESCE(", "aggregate_zero_open", &reference)?;
        sum_guard(w, &reference, &mut |w| {
            w.syntax("CASE WHEN ", "aggregate_filter_open", &reference)?;
            w.scalar(test, alias)?;
            w.syntax(" THEN ", "aggregate_filter_then", &reference)?;
            w.scalar(argument(column)?, alias)?;
            w.syntax(" END", "aggregate_filter_close", &reference)
        })?;
        w.syntax(", 0)", "aggregate_zero_close", &reference)?;
        w.enclose("aggregate", &reference, start);
        return Ok(());
    }
    if grouping::mysql_sum_guarded(w.ast, family, column) {
        if column.distinct || set(&column.argument_cast) || set(&column.result_cast) {
            return Err(unrenderable("MySQL sum"));
        }
        sum_guard(w, &reference, &mut |w| w.scalar(argument(column)?, alias))?;
        w.enclose("aggregate", &reference, start);
        return Ok(());
    }
    let tested = grouping::GROUP_TEST_FUNCTIONS.contains(&function);
    let element = grouping::ORDERED_VALUE_FUNCTIONS.contains(&function);
    if tested {
        w.syntax("(", "aggregate_test_open", &reference)?;
    }
    let root = grouping::rooted(family, function);
    if root {
        w.syntax("SQRT(", "aggregate_root_open", &reference)?;
    }
    if function == "filtered_sum" {
        w.syntax("COALESCE(", "aggregate_zero_open", &reference)?;
    }
    if element {
        w.syntax("(", "aggregate_element_open", &reference)?;
    }
    if column.result_cast.is_some() {
        w.syntax("CAST(", "aggregate_result_cast_open", &reference)?;
    }
    w.syntax(
        &format!("{}(", column.spelling),
        "aggregate_open",
        &reference,
    )?;
    if grouping::FILTERED_FUNCTIONS.contains(&function) {
        // CASE WHEN test THEN 1 END, or THEN the cast value of a sum: a test that is not True
        // takes no branch and adds nothing. `all` counts the rows whose test is not True.
        let test = if function == "filtered_sum" {
            column.delimiter.as_ref()
        } else {
            column.argument.as_ref()
        };
        let test = match test {
            Some(test) if !column.distinct && column.order_by.is_empty() => test,
            _ => return Err(unrenderable("conditional aggregate")),
        };
        w.syntax("CASE WHEN ", "aggregate_filter_open", &reference)?;
        w.scalar(test, alias)?;
        w.syntax(" THEN ", "aggregate_filter_then", &reference)?;
        if function == "group_all" {
            w.syntax("NULL ELSE 1", "aggregate_filter_else", &reference)?;
        } else if function != "filtered_sum" {
            w.syntax("1", "aggregate_filter_one", &reference)?;
        } else {
            let Some(cast) = &column.argument_cast else {
                return Err(unrenderable("conditional sum"));
            };
            w.syntax("CAST(", "aggregate_argument_cast_open", &reference)?;
            w.scalar(argument(column)?, alias)?;
            w.syntax(
                &format!(" AS {cast})"),
                "aggregate_argument_cast_close",
                &reference,
            )?;
        }
        w.syntax(" END", "aggregate_filter_close", &reference)?;
    } else if column.argument.is_none() {
        // count() consumes the complete input BAG, so COUNT(*) is the whole row count.
        w.syntax("*", "aggregate_row_count", &reference)?;
    } else if grouping::ORDERED_FUNCTIONS.contains(&function) {
        if column.distinct
            || column.argument_cast.is_some()
            || column.delimiter.is_none() == (function == "string_agg")
            || column.order_by.is_empty()
        {
            return Err(unrenderable("ordered aggregate"));
        }
        w.scalar(argument(column)?, alias)?;
        if let Some(delimiter) = &column.delimiter {
            w.syntax(", ", "aggregate_separator", &reference)?;
            w.scalar(delimiter, alias)?;
        }
        w.syntax(" ORDER BY ", "aggregate_order", &reference)?;
        for (position, item) in column.order_by.iter().enumerate() {
            if position > 0 {
                w.syntax(", ", "aggregate_order_separator", &reference)?;
            }
            w.scalar(&item.value, alias)?;
            let (text, role) = aggregate_direction(function, &item.direction)?;
            w.syntax(&text, &role, &reference)?;
        }
    } else if function == "count_distinct_tuple" {
        // COUNT(DISTINCT CASE WHEN a IS NOT NULL AND b IS NOT NULL THEN ROW(a, b) END), on
        // MySQL its own COUNT(DISTINCT a, b): a row with any NULL field counts nothing.
        let members: Vec<&RowValue> = std::iter::once(argument(column)?)
            .chain(&column.extra_arguments)
            .collect();
        if !column.distinct
            || column.argument_cast.is_some()
            || column.delimiter.is_some()
            || !column.order_by.is_empty()
            || members.len() < 2
        {
            return Err(unrenderable("count_distinct_tuple"));
        }
        let native = family == "mysql";
        w.syntax("DISTINCT ", "aggregate_distinct", &reference)?;
        if !native {
            w.syntax("CASE WHEN ", "aggregate_tuple_open", &reference)?;
            for (position, member) in members.iter().enumerate() {
                w.scalar(member, alias)?;
                let last = position == members.len() - 1;
                let (text, role) = if last {
                    (" IS NOT NULL THEN ROW(", "aggregate_tuple_then")
                } else {
                    (" IS NOT NULL AND ", "aggregate_tuple_and")
                };
                w.syntax(text, role, &reference)?;
            }
        }
        for (position, member) in members.iter().enumerate() {
            if position > 0 {
                w.syntax(", ", "aggregate_separator", &reference)?;
            }
            w.scalar(member, alias)?;
        }
        if !native {
            w.syntax(") END", "aggregate_tuple_close", &reference)?;
        }
    } else if grouping::QUANTILE_FUNCTIONS.contains(&function) {
        // PERCENTILE_CONT(fraction) WITHIN GROUP (ORDER BY CAST(x AS float8)).
        let cast = match &column.argument_cast {
            Some(cast)
                if !column.distinct
                    && column.order_by.is_empty()
                    && column.delimiter.is_none() == (function == "median") =>
            {
                cast
            }
            _ => return Err(unrenderable("quantile")),
        };
        match &column.delimiter {
            None => w.syntax("0.5", "aggregate_fraction", &reference)?,
            Some(fraction) => w.scalar(fraction, alias)?,
        }
        w.syntax(") WITHIN GROUP (ORDER BY ", "aggregate_within", &reference)?;
        w.syntax("CAST(", "aggregate_argument_cast_open", &reference)?;
        w.scalar(argument(column)?, alias)?;
        w.syntax(
            &format!(" AS {cast})"),
            "aggregate_argument_cast_close",
            &reference,
        )?;
    } else if rows::mysql_counted_operation(family, column) {
        let [(opening, opened), (closing, closed)] = rows::MYSQL_COUNTED_OPERATION;
        w.syntax(opened, opening, &reference)?;
        w.scalar(argument(column)?, alias)?;
        w.syntax(closed, closing, &reference)?;
    } else {
        if column.distinct {
            w.syntax("DISTINCT ", "aggregate_distinct", &reference)?;
        }
        if column.argument_cast.is_some() {
            w.syntax("CAST(", "aggregate_argument_cast_open", &reference)?;
        }
        w.scalar(argument(column)?, alias)?;
        if let Some(cast) = &column.argument_cast {
            w.syntax(
                &format!(" AS {cast})"),
                "aggregate_argument_cast_close",
                &reference,
            )?;
        }
    }
    w.syntax(")", "aggregate_close", &reference)?;
    if let Some(cast) = &column.result_cast {
        w.syntax(
            &format!(" AS {cast})"),
            "aggregate_result_cast_close",
            &reference,
        )?;
    }
    if root {
        w.syntax(")", "aggregate_root_close", &reference)?;
    }
    if function == "filtered_sum" {
        w.syntax(", 0)", "aggregate_zero_close", &reference)?;
    }
    if tested {
        let close = if function == "group_any" {
            " > 0)"
        } else {
            " = 0)"
        };
        w.syntax(close, "aggregate_test_close", &reference)?;
    }
    if element {
        w.syntax(")[1]", "aggregate_element_close", &reference)?;
    }
    w.enclose("aggregate", &reference, start);
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:1407`: the exact OVER body, shared by an
/// inline use and a WINDOW definition.
pub fn _window_specification(
    w: &mut _Writer<'_>,
    specification: &WindowSpecification,
    reference: &Subject,
    alias: &str,
) -> Raises<()> {
    if !specification.partitions.is_empty() {
        w.syntax("PARTITION BY ", "window_partition", reference)?;
        for (position, (_binding, read)) in specification.partitions.iter().enumerate() {
            if position > 0 {
                w.syntax(", ", "window_partition_separator", reference)?;
            }
            let terminal = Subject::from(&read.terminal);
            w.identifier(alias, "window_partition_scope", &terminal)?;
            w.syntax(".", "window_partition_qualifier", reference)?;
            w.identifier(&read.name, "window_partition_column", &terminal)?;
        }
    }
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
            w.identifier(alias, "window_order_scope", &terminal)?;
            w.syntax(".", "window_order_qualifier", reference)?;
            w.identifier(&item.read.name, "window_order_column", &terminal)?;
            let direction = match item.direction.as_str() {
                "asc" => " ASC",
                "desc" => " DESC",
                _ => return Err(unrenderable("window order direction")),
            };
            w.syntax(direction, "window_order_direction", reference)?;
        }
    }
    if let Some(frame) = &specification.frame {
        if !specification.partitions.is_empty() || !specification.orders.is_empty() {
            w.syntax(" ", "window_frame_separator", reference)?;
        }
        let unit = windowing::UNIT_SPELLING
            .iter()
            .find(|(unit, _)| *unit == frame.unit)
            .map(|(_, spelling)| *spelling)
            .ok_or_else(|| unrenderable("window frame unit"))?;
        w.syntax(&format!("{unit} BETWEEN "), "window_frame_unit", reference)?;
        w.syntax(&frame.start.1, "window_frame_start", reference)?;
        w.syntax(" AND ", "window_frame_and", reference)?;
        w.syntax(&frame.end.1, "window_frame_end", reference)?;
        if let Some(spelling) = frame.exclusion.and_then(windowing::EXCLUSION_SPELLING) {
            w.syntax(&format!(" {spelling}"), "window_frame_exclusion", reference)?;
        }
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:1452`: one generated WINDOW clause listing
/// every named definition in order.
pub fn _window_clause(w: &mut _Writer<'_>, stage: Option<&WindowStage>, alias: &str) -> Raises<()> {
    let Some(stage) = stage.filter(|stage| !stage.definitions.is_empty()) else {
        return Ok(());
    };
    let stage_ref = Subject::from(&stage.r#ref);
    w.syntax(" WINDOW ", "window_clause", &stage_ref)?;
    for definition in &stage.definitions {
        if definition.index != 0 {
            w.syntax(", ", "window_clause_separator", &stage_ref)?;
        }
        let reference = Subject::from(&definition.symbol.binding);
        w.identifier(&definition.symbol.name, "window_definition", &reference)?;
        w.syntax(" AS ", "window_definition_as", &reference)?;
        let start = w.offset;
        w.syntax("(", "window_spec_open", &reference)?;
        _window_specification(w, &definition.specification, &reference, alias)?;
        w.syntax(")", "window_spec_close", &reference)?;
        w.enclose("window_specification", &reference, start);
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:1471`: one window occurrence: its
/// spelling, then its exact OVER specification.
pub fn _window_value(w: &mut _Writer<'_>, column: &WindowColumn, alias: &str) -> Raises<()> {
    let reference = Subject::from(&column.window.r#ref());
    let start = w.offset;
    if column.result_cast.is_some() {
        w.syntax("CAST(", "window_result_cast_open", &reference)?;
    }
    let spelling = windowing::SPELLING
        .iter()
        .find(|(function, _)| *function == column.function)
        .map(|(_, spelling)| *spelling)
        .ok_or_else(|| unrenderable("window function"))?;
    w.syntax(&format!("{spelling}("), "window_open", &reference)?;
    if column.function == "count" && column.arguments.is_empty() {
        // count() counts every row of the frame, as COUNT(*) does.
        w.syntax("*", "window_row_count", &reference)?;
    }
    // MySQL takes the MIN or MAX of a window's first ORDER BY key from the edge of a ROWS frame
    // alone and gives NULL where a NULL or no row stands there. It knows the key through a merged
    // CTE, under any name. COALESCE of the one argument keeps its type and stops that.
    let specification = &column.specification;
    let coalesced = w.family() == "mysql"
        && matches!(column.function.as_str(), "min" | "max")
        && !specification.orders.is_empty()
        && (specification.frame.as_ref()).is_some_and(|frame| frame.unit == "rows");
    for argument in &column.arguments {
        if argument.position != 0 {
            w.syntax(", ", "window_argument_separator", &reference)?;
        }
        if let Some(read) = &argument.read {
            if column.argument_cast.is_some() {
                w.syntax("CAST(", "window_argument_cast_open", &reference)?;
            }
            if coalesced {
                w.syntax("COALESCE(", "window_argument_coalesce_open", &reference)?;
            }
            let terminal = Subject::from(&read.terminal);
            w.identifier(alias, "window_argument_scope", &terminal)?;
            w.syntax(".", "window_argument_qualifier", &reference)?;
            w.identifier(&read.name, "window_argument_column", &terminal)?;
            if coalesced {
                w.syntax(")", "window_argument_coalesce_close", &reference)?;
            }
            if let Some(cast) = &column.argument_cast {
                w.syntax(
                    &format!(" AS {cast})"),
                    "window_argument_cast_close",
                    &reference,
                )?;
            }
        } else if let Some(parameter) = &argument.parameter {
            if !windowing::COUNT_ROLES.contains(&argument.role.as_str()) {
                w.parameter_read(parameter)?;
            } else if w.family() == "postgres" {
                // PostgreSQL's structural count is int4; the int8 anchor is cast.
                w.syntax("CAST(", "window_count_open", &reference)?;
                w.parameter_read(parameter)?;
                w.syntax(" AS pg_catalog.int4)", "window_count_close", &reference)?;
            } else {
                // MySQL refuses CAST(? AS SIGNED) as a LAG/LEAD offset or NTILE count; every
                // MySQL count is a bare placeholder.
                let subject = Subject::from(parameter.original.r#ref());
                w.emit("?", "parameter", "Int", &subject)?;
            }
        } else {
            let literal = argument
                .literal
                .as_ref()
                .ok_or_else(|| unrenderable("window argument"))?;
            w.emit(literal, "literal", "window_argument_literal", &reference)?;
        }
    }
    w.syntax(")", "window_close", &reference)?;
    w.syntax(" OVER ", "window_over", &reference)?;
    let specification = &column.specification;
    if let Some(symbol) = &specification.symbol {
        w.identifier(&symbol.name, "window_reference", &reference)?;
    } else {
        let inner = w.offset;
        w.syntax("(", "window_spec_open", &reference)?;
        _window_specification(w, specification, &reference, alias)?;
        w.syntax(")", "window_spec_close", &reference)?;
        w.enclose("window_specification", &reference, inner);
    }
    if let Some(cast) = &column.result_cast {
        w.syntax(
            &format!(" AS {cast})"),
            "window_result_cast_close",
            &reference,
        )?;
    }
    w.enclose("window", &reference, start);
    Ok(())
}

/// `column.export.ref` of one stage column.
fn export_subject(column: &RowColumn) -> Subject {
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
fn column_label(column: &RowColumn) -> Raises<&str> {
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

/// Compute each SUM and its frame once. Repeating a ROWS window in the
/// overflow guard could pick a different ordering among tied rows.
fn window_guard_projection(w: &mut _Writer<'_>, body: &RowBody, alias: &str) -> Raises<()> {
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
            && c.function == "sum"
        {
            let subject = Subject::from(&c.window.r#ref());
            w.syntax("CASE WHEN ", "frame_guard_open", &subject)?;
            read(w)?;
            w.syntax(" > 9223372036854775807 THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN ", "frame_guard_high", &subject)?;
            read(w)?;
            w.syntax(" < -9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS SIGNED) ELSE CAST(", "frame_guard_low", &subject)?;
            read(w)?;
            w.syntax(" AS SIGNED) END", "frame_guard_close", &subject)?;
        } else {
            read(w)?;
        }
        w.syntax(" AS ", "alias", &export)?;
        w.identifier(label, "label", &export)?;
    }
    w.syntax(" FROM (", "checked_from", &block)
}

/// py: `_project/project_sql_emission_rendering.py:1537`: one stage body: its columns, its
/// scan, its grouping and its filter.
pub fn _row_select(w: &mut _Writer<'_>, body: &RowBody) -> Raises<()> {
    let scan = &body.scan;
    let alias = scan.symbol().name.as_str();
    let guarded = w.family() == "mysql"
        && body
            .columns
            .iter()
            .any(|column| matches!(column, RowColumn::Window(c) if c.function == "sum"));
    if guarded {
        window_guard_projection(w, body, alias)?;
    }
    let ranked = match body.aggregation.as_deref() {
        Some(stage) if grouping::ranked_body(w.family(), Some(stage)) => {
            let layout =
                grouping::ranked_layout(stage).ok_or_else(|| unrenderable("ranked aggregation"))?;
            Some((stage, layout))
        }
        _ => None,
    };
    w.syntax("SELECT ", "select", &Subject::from(&body.block.r#ref()))?;
    for (position, column) in body.columns.iter().enumerate() {
        let export = export_subject(column);
        if position > 0 {
            w.syntax(", ", "separator", &export)?;
        }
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
            RowColumn::Carry(c) => {
                w.identifier(alias, "carry_scope", &Subject::from(&c.input_port))?;
                w.syntax(".", "carry_qualifier", &export)?;
                w.identifier(
                    &c.read.name,
                    "carry_column",
                    &Subject::from(&c.read.terminal),
                )?;
            }
            RowColumn::AggregateKey(c) => {
                w.identifier(alias, "group_key_scope", &Subject::from(&c.input_port))?;
                w.syntax(".", "group_key_qualifier", &export)?;
                w.identifier(
                    &c.read.name,
                    "group_key_column",
                    &Subject::from(&c.read.terminal),
                )?;
            }
            RowColumn::AggregateProjection(c) => {
                w.identifier(alias, "result_scope", &Subject::from(&c.input_port))?;
                w.syntax(".", "result_qualifier", &export)?;
                w.identifier(
                    &c.read.name,
                    "result_column",
                    &Subject::from(&c.read.terminal),
                )?;
            }
            RowColumn::AggregateValue(c) => {
                match ranked.as_ref().and_then(|(_, layout)| {
                    layout
                        .ranks
                        .iter()
                        .find(|(ranked, _)| Arc::ptr_eq(ranked, c))
                }) {
                    Some((_, rank)) => _ranked_value(w, c, alias, rank)?,
                    None => _aggregate_value(w, c, alias)?,
                }
            }
            RowColumn::Window(c) => _window_value(w, c, alias)?,
            RowColumn::WindowProjection(c) => {
                w.identifier(alias, "window_result_scope", &Subject::from(&c.input_port))?;
                w.syntax(".", "window_result_qualifier", &export)?;
                w.identifier(
                    &c.read.name,
                    "window_result_column",
                    &Subject::from(&c.read.terminal),
                )?;
            }
            RowColumn::Value(c) => w.scalar(&c.value, alias)?,
        }
        w.syntax(" AS ", "alias", &export)?;
        w.identifier(column_label(column)?, "label", &export)?;
    }
    if let Some((stage, layout)) = ranked {
        ranked_rows(w, body, alias, stage, &layout)?;
    } else {
        _scan_from(w, scan, alias)?;
    }
    for lateral in &body.laterals {
        _collect_lateral(w, lateral)?;
    }
    _grouping_tail(w, body, alias)?;
    if guarded {
        let block = Subject::from(&body.block.r#ref());
        w.syntax(") AS ", "checked_alias", &block)?;
        w.identifier(alias, "checked_input", &block)?;
    }
    Ok(())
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
                _row_select(w, &scan.body)?;
                w.syntax(")", "inline_close", &reference)?;
            } else {
                w.unit_read(&unit, "stage_reference", &reference)?;
            }
            w.syntax(" AS ", "alias", &block)?;
            w.identifier(alias, "stage_scope", &block)?;
            w.copy_columns(&unit)
        }
        Scan::Result(_) => Err(unrenderable("result scan in a row body")),
    }
}

/// py: `_project/project_sql_emission_rendering.py:1633`: one body's GROUP BY, window clause
/// and filter, after its FROM.
pub fn _grouping_tail(w: &mut _Writer<'_>, body: &RowBody, alias: &str) -> Raises<()> {
    if let Some(stage) = body.aggregation.as_deref()
        && !stage.keys.is_empty()
    {
        group_by(w, stage, alias)?;
    }
    _window_clause(w, body.window.as_deref(), alias)?;
    if let Some(predicate) = &body.predicate {
        let satisfying = body.block.kind().value() == "satisfying";
        w.syntax(
            " WHERE ",
            if satisfying { "satisfying" } else { "where" },
            &Subject::from(&predicate.original.r#ref()),
        )?;
        w.condition(&predicate.value, alias)?;
    }
    Ok(())
}

/// GROUP BY binds the actual input expressions, never an output alias or an ordinal: a
/// constant-valued key groups by its established value.
fn group_by(w: &mut _Writer<'_>, stage: &AggregateStage, alias: &str) -> Raises<()> {
    w.syntax(
        " GROUP BY ",
        "group_by",
        &Subject::from(&stage.aggregation.r#ref()),
    )?;
    for (position, column) in stage.keys.iter().enumerate() {
        let key = match column {
            StageKey::Key(key) => key,
            StageKey::Group(group) => {
                if position > 0 {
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
                continue;
            }
        };
        let subject = Subject::from(&key.key.r#ref());
        if position > 0 {
            w.syntax(", ", "group_separator", &subject)?;
        }
        let start = w.offset;
        w.identifier(alias, "grouping_scope", &Subject::from(&key.input_port))?;
        w.syntax(".", "grouping_qualifier", &subject)?;
        w.identifier(
            &key.read.name,
            "grouping_column",
            &Subject::from(&key.read.terminal),
        )?;
        w.enclose("grouping", &subject, start);
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:1679`: one result body: DISTINCT, the
/// carried visible tuple, ORDER BY and LIMIT, over the definition's closed projection stage.
pub fn _result_select(w: &mut _Writer<'_>, body: &RowResultBody) -> Raises<()> {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    let scan = &body.scan;
    let alias = scan.symbol.name.as_str();
    let reference = Subject::from(
        &body
            .boundaries
            .first()
            .ok_or_else(|| unrenderable("result boundary"))?
            .r#ref(),
    );
    w.syntax("SELECT ", "select", &reference)?;
    // Phase88 88A R3 (`docs/language.md`, Rewrite rules): a DISTINCT over input already
    // distinct, the site of an R3 record of the request's checked rewrite, is a plain SELECT.
    if let Some(distinct) = &body.distinct
        && !w.rewritten(
            pietto_plan::_project::project_sql_plan_rewrites::ProjectSQLRewriteRule::R3,
            distinct.distinct.as_project().map(|d| &d.r#ref),
        )
    {
        w.syntax(
            "DISTINCT ",
            "distinct",
            &Subject::from(&distinct.distinct.r#ref()),
        )?;
    }
    for (position, column) in body.columns.iter().enumerate() {
        let (export, projection_port) = match column {
            R::ResultColumn(c) => (&c.export, &c.projection_port),
            R::ResultGroupColumn(c) => (&c.export, &c.projection_port),
        };
        let export = Subject::from(&export.plan_ref());
        let projection_port = Subject::from(&projection_port.plan_ref());
        if position > 0 {
            w.syntax(", ", "separator", &export)?;
        }
        let c = match column {
            R::ResultGroupColumn(c) => {
                _carriers(
                    w,
                    &c.carriers,
                    alias,
                    "result_carry_scope",
                    &projection_port,
                    None,
                )?;
                continue;
            }
            R::ResultColumn(c) => c,
        };
        w.identifier(alias, "result_carry_scope", &projection_port)?;
        w.syntax(".", "result_carry_qualifier", &export)?;
        w.identifier(
            &c.read.name,
            "result_carry_column",
            &Subject::from(&c.read.terminal),
        )?;
        w.syntax(" AS ", "alias", &export)?;
        w.identifier(&c.label, "label", &export)?;
    }
    if let Some(ordinal) = &body.ordinal {
        w.syntax(
            ", ",
            "separator",
            &Subject::from(&ordinal.order.order.r#ref()),
        )?;
        _ordinal(w, ordinal)?;
    }
    let reference = Subject::from(&scan.body.block.r#ref());
    w.syntax(" FROM ", "from", &reference)?;
    let unit = Unit::Row(scan.body.clone());
    if inline_body(&unit) {
        // A capturing let's projection is the derived relation it orders.
        w.syntax("(", "inline_open", &reference)?;
        _row_select(w, &scan.body)?;
        w.syntax(")", "inline_close", &reference)?;
    } else {
        w.unit_read(&unit, "stage_reference", &reference)?;
    }
    let boundary = Subject::from(&scan.boundary.r#ref());
    w.syntax(" AS ", "alias", &boundary)?;
    w.identifier(alias, "result_scope", &boundary)?;
    w.copy_columns(&unit)?;
    if let Some(order) = &body.order {
        w.syntax(
            " ORDER BY ",
            "order_by",
            &Subject::from(&order.order.r#ref()),
        )?;
        for item in &order.items {
            let reference = Subject::from(&item.item.r#ref());
            if item.position != 0 {
                w.syntax(", ", "order_separator", &reference)?;
            }
            let start = w.offset;
            let operation = item
                .integer_key
                .map(|op| resulting::key_tokens(op, w.family()));
            if let Some((before, _, _)) = &operation {
                w.syntax(before, "order_math_open", &reference)?;
            }
            w.identifier(alias, "order_scope", &Subject::from(&item.port.plan_ref()))?;
            w.syntax(".", "order_qualifier", &reference)?;
            w.identifier(
                &item.read.name,
                "order_column",
                &Subject::from(&item.read.terminal),
            )?;
            if let Some((_, literal, after)) = operation {
                if let Some((operator, amount)) = literal {
                    w.syntax(&operator, "order_math_operator", &reference)?;
                    w.emit(
                        &amount.to_string(),
                        "literal",
                        "order_math_value",
                        &reference,
                    )?;
                }
                w.syntax(&after, "order_math_close", &reference)?;
            }
            w.syntax(
                &format!(" {}", direction(&item.direction)?),
                "order_direction",
                &reference,
            )?;
            w.enclose("order_item", &reference, start);
        }
    }
    if let Some(limit) = &body.limit {
        let reference = Subject::from(&limit.limit.r#ref());
        w.syntax(" LIMIT ", "limit", &reference)?;
        w.emit(
            &limit.value.to_string(),
            "literal",
            "limit_value",
            &reference,
        )?;
    }
    Ok(())
}

/// `resulting.DIRECTIONS[direction]`.
fn direction(direction: &str) -> Raises<&'static str> {
    resulting::DIRECTIONS
        .iter()
        .find(|(d, _)| *d == direction)
        .map(|(_, spelling)| *spelling)
        .ok_or_else(|| unrenderable("order direction"))
}

/// py: `_project/project_sql_emission_rendering.py:1743`: a nested group's count and arrays,
/// each one physical column of `scope`.
pub fn _carriers(
    w: &mut _Writer<'_>,
    carriers: &[(String, String, PlanRef)],
    scope: &str,
    role: &str,
    subject: &Subject,
    expression: Option<&Subject>,
) -> Raises<()> {
    for (index, (read, label, carrier)) in carriers.iter().enumerate() {
        let carrier = Subject::from(carrier);
        if index > 0 {
            w.syntax(", ", "separator", &carrier)?;
        }
        let start = w.offset;
        w.identifier(scope, role, subject)?;
        w.syntax(".", "qualifier", &carrier)?;
        w.identifier(read, "collect_carrier_column", &carrier)?;
        if let Some(expression) = expression.filter(|_| index == 0) {
            w.enclose("reference", expression, start);
        }
        w.syntax(" AS ", "alias", &carrier)?;
        w.identifier(label, "label", &carrier)?;
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:1758`: `ROW_NUMBER() OVER (ORDER BY <the
/// terminal's ORDER items>) AS c<V>`.
pub fn _ordinal(w: &mut _Writer<'_>, ordinal: &CollectOrdinal) -> Raises<()> {
    let reference = Subject::from(&ordinal.order.order.r#ref());
    w.syntax("ROW_NUMBER() OVER (ORDER BY ", "ordinal_window", &reference)?;
    for (position, (item, name, item_direction)) in ordinal.keys.iter().enumerate() {
        let item_ref = Subject::from(&item.item.r#ref());
        if position > 0 {
            w.syntax(", ", "order_separator", &item_ref)?;
        }
        w.identifier(
            &ordinal.scope.name,
            "order_scope",
            &Subject::from(&item.port.plan_ref()),
        )?;
        w.syntax(".", "order_qualifier", &item_ref)?;
        w.identifier(name, "order_column", &Subject::from(&item.read.terminal))?;
        w.syntax(
            &format!(" {}", direction(item_direction)?),
            "order_direction",
            &item_ref,
        )?;
    }
    w.syntax(")", "ordinal_window", &reference)?;
    w.syntax(" AS ", "alias", &reference)?;
    w.identifier(&ordinal.symbol.name, "ordinal_column", &reference)
}

/// py: `_project/project_sql_emission_rendering.py:1779`: one Collect read: `LEFT JOIN LATERAL
/// (SELECT COUNT(*) AS "n", ARRAY_AGG(e.c<j> ORDER BY e.<ordinal>) AS "a<j>", ... FROM
/// <terminal> AS e) AS g ON TRUE`; a DISTINCT terminal is wrapped by its ordinal SELECT.
pub fn _collect_lateral(w: &mut _Writer<'_>, lateral: &CollectLateral) -> Raises<()> {
    let reference = Subject::from(&lateral.collect.r#ref());
    let target = &lateral.target;
    let Producer::Unit(unit) = &target.producer else {
        return Err(unrenderable("collect producer"));
    };
    let use_ref = Subject::from(&target.r#use.r#ref());
    let scope = target.symbol.name.as_str();
    w.syntax(" LEFT JOIN LATERAL (", "collect_lateral_open", &reference)?;
    w.syntax("SELECT ", "select", &reference)?;
    w.syntax("COUNT(*)", "collect_count", &reference)?;
    w.syntax(" AS ", "alias", &reference)?;
    w.identifier(collecting::COUNT, "label", &reference)?;
    for (child, read, order, alias) in &lateral.arrays {
        let child = Subject::from(child);
        w.syntax(", ", "separator", &child)?;
        w.syntax("ARRAY_AGG(", "collect_array", &child)?;
        w.identifier(scope, "collect_reference", &use_ref)?;
        w.syntax(".", "qualifier", &child)?;
        w.identifier(read, "collect_array", &child)?;
        w.syntax(" ORDER BY ", "collect_array_order", &child)?;
        w.identifier(scope, "collect_reference", &use_ref)?;
        w.syntax(".", "qualifier", &child)?;
        w.identifier(order, "ordinal_column", &child)?;
        w.syntax(")", "collect_array", &child)?;
        w.syntax(" AS ", "alias", &child)?;
        w.identifier(alias, "label", &child)?;
    }
    w.syntax(" FROM ", "from", &reference)?;
    if let Some(wrapper) = &lateral.wrapper {
        w.syntax("(", "distinct_wrapper_open", &reference)?;
        w.syntax("SELECT ", "select", &reference)?;
        // Each wrapper column is labelled with the name its array reads.
        if lateral.arrays.len() != lateral.sources.len() {
            return Err(unrenderable("collect wrapper width"));
        }
        for (position, ((child, read, _, _), source)) in
            lateral.arrays.iter().zip(&lateral.sources).enumerate()
        {
            let child = Subject::from(child);
            if position > 0 {
                w.syntax(", ", "separator", &child)?;
            }
            w.identifier(&wrapper.name, "result_carry_scope", &child)?;
            w.syntax(".", "result_carry_qualifier", &child)?;
            w.identifier(source, "result_carry_column", &child)?;
            w.syntax(" AS ", "alias", &child)?;
            w.identifier(read, "label", &child)?;
        }
        let order = Subject::from(&lateral.ordinal.order.order.r#ref());
        w.syntax(", ", "separator", &order)?;
        _ordinal(w, &lateral.ordinal)?;
        w.syntax(" FROM ", "from", &reference)?;
    }
    let block = unit_subject(unit)?;
    if inline_body(unit) {
        // A captured let is the derived relation of its own read.
        w.syntax("(", "inline_open", &block)?;
        _unit_select(w, unit)?;
        w.syntax(")", "inline_close", &block)?;
    } else {
        let symbol = unit
            .symbol()
            .ok_or_else(|| unrenderable("named producer"))?;
        w.identifier(&symbol.name, "collect_reference", &block)?;
    }
    if let Some(wrapper) = &lateral.wrapper {
        w.syntax(" AS ", "alias", &reference)?;
        w.identifier(&wrapper.name, "result_scope", &reference)?;
        w.syntax(")", "distinct_wrapper_close", &reference)?;
    }
    w.syntax(" AS ", "alias", &use_ref)?;
    w.identifier(scope, "collect_reference", &use_ref)?;
    w.syntax(") AS ", "collect_lateral_close", &reference)?;
    w.identifier(&lateral.symbol.name, "collect_scope", &reference)?;
    w.syntax(" ON TRUE", "collect_on_true", &reference)
}

/// py: `_project/project_sql_emission_rendering.py:1843`: one CTE header: each terminal's
/// name, a nested group's array columns after its count, and a collected terminal's ordinal.
pub fn _cte_columns(w: &mut _Writer<'_>, unit: &Unit) -> Raises<()> {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    type Carriers<'u> = Option<&'u [(String, String, PlanRef)]>;
    // Each written column's carriers when it is a nested group (WithheldPort excluded).
    let columns: Vec<Carriers<'_>> = match unit {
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
    let columns = if columns.len() == cte_columns.len() {
        columns
    } else {
        Vec::new()
    };
    for (position, symbol) in cte_columns.iter().enumerate() {
        let binding = Subject::from(&symbol.binding);
        if position > 0 {
            w.syntax(", ", "terminal_separator", &binding)?;
        }
        w.identifier(&symbol.name, "terminal_column", &binding)?;
        if let Some(Some(carriers)) = columns.get(position) {
            for (_, label, subject) in carriers.iter().skip(1) {
                let subject = Subject::from(subject);
                w.syntax(", ", "terminal_separator", &subject)?;
                w.identifier(label, "collect_carrier_column", &subject)?;
            }
        }
    }
    if let Unit::Result(u) = unit
        && let Some(ordinal) = &u.ordinal
    {
        let reference = Subject::from(&ordinal.order.order.r#ref());
        w.syntax(", ", "terminal_separator", &reference)?;
        w.identifier(&ordinal.symbol.name, "ordinal_column", &reference)?;
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:1869`: one operand, a wrapper SELECT over
/// its producer's complete terminal, labelled with the SET-owned output labels.
pub fn _set_operand_select(
    w: &mut _Writer<'_>,
    unit: &SetBody,
    operand: &SetOperandBody,
    numbered: bool,
) -> Raises<()> {
    let reference = Subject::from(&operand.operand.r#ref());
    let alias = operand.symbol.name.as_str();
    let counted = mysql_counted(w, unit);
    w.syntax("(", "set_operand_open", &reference)?;
    w.syntax("SELECT ", "select", &reference)?;
    if operand.columns.len() != operand.inputs.len() || operand.columns.len() != unit.columns.len()
    {
        return Err(unrenderable("set operand width"));
    }
    for (position, ((column, input), output)) in operand
        .columns
        .iter()
        .zip(&operand.inputs)
        .zip(&unit.columns)
        .enumerate()
    {
        let subject = Subject::from(&input.r#ref());
        if position > 0 {
            w.syntax(", ", "separator", &subject)?;
        }
        // Inside a statement MySQL makes such a set's column NOT NULL when the column of one
        // operand is, and then reads NULL as 0 or ''. IF keeps the type and is nullable.
        let nullable = counted && may_be_null(output);
        if nullable {
            w.syntax("IF(TRUE, ", "set_nullable_open", &subject)?;
        }
        w.identifier(alias, "set_input_scope", &subject)?;
        w.syntax(".", "set_input_qualifier", &subject)?;
        w.identifier(
            &column.name,
            "set_input_column",
            &Subject::from(&column.terminal),
        )?;
        if nullable {
            w.syntax(", NULL)", "set_nullable_close", &subject)?;
        }
        w.syntax(" AS ", "alias", &subject)?;
        let label = if numbered_set(w, unit) {
            inner_label(unit, output)
        } else {
            output.label.clone()
        };
        w.identifier(&label, "label", &Subject::from(&output.export.r#ref()))?;
    }
    if numbered {
        let reads = operand.columns.iter().zip(&operand.inputs);
        let reads = reads.map(|(column, input)| {
            let terminal = Subject::from(&column.terminal);
            (
                column.name.as_str(),
                Subject::from(&input.r#ref()),
                terminal,
            )
        });
        set_number(w, &reference, alias, reads)?;
    }
    w.syntax(" FROM ", "from", &reference)?;
    match &operand.producer {
        Producer::Source(bound) => {
            let source = operand
                .source
                .as_ref()
                .ok_or_else(|| unrenderable("set operand source"))?;
            let relation = Subject::from(&source.r#ref());
            w.identifier(&bound.namespace, "set_namespace", &relation)?;
            w.syntax(".", "set_qualifier", &relation)?;
            w.identifier(&bound.name, "set_relation", &relation)?;
        }
        Producer::Unit(producer) => {
            w.unit_read(producer, "set_reference", &unit_subject(producer)?)?;
        }
        Producer::Unnest(_) => return Err(unrenderable("set operand producer")),
    }
    w.syntax(" AS ", "set_alias", &reference)?;
    w.identifier(alias, "set_scope", &reference)?;
    if let Producer::Unit(producer) = &operand.producer {
        w.copy_columns(producer)?;
    }
    w.syntax(")", "set_operand_close", &reference)
}

/// Whether MySQL computes this set as an INTERSECT or EXCEPT, in a table that keeps the
/// removed rows beside a hidden counter.
fn mysql_counted(w: &_Writer<'_>, unit: &SetBody) -> bool {
    w.family() == "mysql" && unit.kind != SetOperationKind::Union
}

/// Whether MySQL SQL numbers the copies of the rows of this set.
fn numbered_set(w: &_Writer<'_>, unit: &SetBody) -> bool {
    mysql_counted(w, unit) && unit.quantifier == SetOperationQuantifier::All
}

/// The name of a set column inside its derived table: a final set's labels can differ only in
/// case, which MySQL takes for one name there.
fn inner_label(unit: &SetBody, column: &SetColumn) -> String {
    if unit.r#final {
        format!("c{}", column.ordinal)
    } else {
        column.label.clone()
    }
}

/// Whether an operand may give this set column a NULL.
fn may_be_null(column: &SetColumn) -> bool {
    (column.inputs.iter()).any(|read| {
        (read.realization.as_ref()).is_none_or(|r| r.nullable != BoolOrStr::Bool(false))
    })
}

/// A last column without a name, which nothing reads: the number of each row among its equals.
fn set_number<'a>(
    w: &mut _Writer<'_>,
    reference: &Subject,
    alias: &str,
    reads: impl Iterator<Item = (&'a str, Subject, Subject)>,
) -> Raises<()> {
    w.syntax(
        ", ROW_NUMBER() OVER (PARTITION BY ",
        "set_number_open",
        reference,
    )?;
    for (position, (name, subject, terminal)) in reads.enumerate() {
        if position > 0 {
            w.syntax(", ", "separator", &subject)?;
        }
        w.identifier(alias, "set_number_scope", &subject)?;
        w.syntax(".", "set_number_qualifier", &subject)?;
        w.identifier(name, "set_number_column", &terminal)?;
    }
    w.syntax(")", "set_number_close", reference)
}

/// `SELECT [DISTINCT ]<alias>.<column> AS <label>, ...`: the columns of a set from a derived
/// table, labelled as the set's own (`outer`) or as inside it.
fn set_derived_columns(
    w: &mut _Writer<'_>,
    unit: &SetBody,
    alias: &str,
    distinct: bool,
    outer: bool,
) -> Raises<()> {
    w.syntax("SELECT ", "select", &Subject::from(&unit.body.r#ref()))?;
    if distinct {
        w.syntax("DISTINCT ", "distinct", &Subject::from(&unit.body.r#ref()))?;
    }
    for (position, column) in unit.columns.iter().enumerate() {
        let subject = Subject::from(&column.source.r#ref());
        if position > 0 {
            w.syntax(", ", "separator", &subject)?;
        }
        let inner = inner_label(unit, column);
        w.identifier(alias, "set_derived_scope", &subject)?;
        w.syntax(".", "set_derived_qualifier", &subject)?;
        w.identifier(&inner, "set_derived_column", &subject)?;
        w.syntax(" AS ", "alias", &subject)?;
        let export = Subject::from(&column.export.r#ref());
        w.identifier(if outer { &column.label } else { &inner }, "label", &export)?;
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:1904`: one SET unit, an explicit left fold
/// of operand SELECTs: `((o0) OP (o1)) OP (o2)`.
pub fn _set_select(w: &mut _Writer<'_>, unit: &SetBody) -> Raises<()> {
    let reference = Subject::from(&unit.body.r#ref());
    let counted = mysql_counted(w, unit);
    // MySQL forgets that a row stood there more than once when the set outgrows its buffer, so
    // ALL numbers equal rows and compares the numbers with DISTINCT.
    let numbered = numbered_set(w, unit);
    // Only a full scan of that table skips the removed rows; a second reader, an index lookup
    // and a one-row read do not. So a CTE selects from the set as a derived table, and MySQL's
    // largest LIMIT, which keeps every row, makes MySQL give the CTE a plain table of its own.
    // An index lookup in the table of a MySQL UNION DISTINCT finds no NULL, so a CTE that may
    // hold one takes the rows of a UNION ALL with SELECT DISTINCT.
    let distinct = w.family() == "mysql"
        && unit.kind == SetOperationKind::Union
        && unit.quantifier == SetOperationQuantifier::Distinct
        && !unit.r#final
        && unit.columns.iter().any(|column| may_be_null(column));
    let derived = counted && (numbered || !unit.r#final) || distinct;
    let alias = format!("u{}", unit.index);
    if derived {
        set_derived_columns(w, unit, &alias, distinct, true)?;
        w.syntax(" FROM (", "set_derived_open", &reference)?;
    }
    let quantifier = match (numbered, distinct) {
        (true, _) => SetOperationQuantifier::Distinct,
        (_, true) => SetOperationQuantifier::All,
        _ => unit.quantifier,
    };
    let operator = format!(" {} ", setting::operator_spelling(unit.kind, quantifier));
    let (first, others) = (unit.operands.split_first()).ok_or_else(|| unrenderable("empty set"))?;
    if numbered && unit.kind == SetOperationKind::Except && others.len() > 1 {
        // `a - b - c` takes the duplicates of b and those of c away: both are numbered as one.
        _set_operand_select(w, unit, first, true)?;
        w.syntax(&operator, "set_operator", &reference)?;
        w.syntax("(", "set_union_open", &reference)?;
        set_derived_columns(w, unit, &alias, false, false)?;
        let names: Vec<String> = (unit.columns.iter())
            .map(|c| inner_label(unit, c))
            .collect();
        let reads = (unit.columns.iter().zip(&names)).map(|(column, name)| {
            let subject = Subject::from(&column.source.r#ref());
            (name.as_str(), subject.clone(), subject)
        });
        set_number(w, &reference, &alias, reads)?;
        w.syntax(" FROM (", "set_derived_open", &reference)?;
        for (position, operand) in others.iter().enumerate() {
            if position > 0 {
                w.syntax(" UNION ALL ", "set_union_operator", &reference)?;
            }
            _set_operand_select(w, unit, operand, false)?;
        }
        w.syntax(") AS ", "set_derived_close", &reference)?;
        w.identifier(&alias, "set_derived_alias", &reference)?;
        w.syntax(")", "set_union_close", &reference)?;
    } else {
        for _ in 1..others.len() {
            w.syntax("(", "set_fold_open", &reference)?;
        }
        _set_operand_select(w, unit, first, numbered)?;
        for (position, operand) in others.iter().enumerate() {
            w.syntax(&operator, "set_operator", &reference)?;
            _set_operand_select(w, unit, operand, numbered)?;
            if position + 1 < others.len() {
                w.syntax(")", "set_fold_close", &reference)?;
            }
        }
    }
    if derived {
        w.syntax(") AS ", "set_derived_close", &reference)?;
        w.identifier(&alias, "set_derived_alias", &reference)?;
    }
    if derived && counted {
        w.syntax(
            " LIMIT 18446744073709551615",
            "set_derived_limit",
            &reference,
        )?;
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:1923`: one VALUES unit, typed rows or a
/// typed empty SELECT for zero rows.
pub fn _values_select(w: &mut _Writer<'_>, unit: &ValuesBody) -> Raises<()> {
    let reference = Subject::from(&unit.body.r#ref());
    let family = w.family();
    if unit.function.is_some() {
        return _function_select(w, unit);
    }
    if unit.rows.is_empty() || unit.r#final {
        w.syntax("SELECT ", "select", &reference)?;
        for (position, column) in unit.columns.iter().enumerate() {
            let subject = Subject::from(&column.source.r#ref());
            if position > 0 {
                w.syntax(", ", "separator", &subject)?;
            }
            if unit.rows.is_empty() {
                w.syntax("CAST(", "anchor_open", &subject)?;
                w.emit("NULL", "literal", &column.realization.tag, &subject)?;
                let suffix = parameters::anchor_suffix(&column.physical, None)?;
                w.syntax(&suffix, "anchor_close", &subject)?;
            } else {
                w.identifier(&unit.scope.name, "values_scope", &subject)?;
                w.syntax(".", "values_qualifier", &subject)?;
                w.identifier(&format!("c{position}"), "values_column", &subject)?;
            }
            w.syntax(" AS ", "alias", &subject)?;
            w.identifier(
                &column.label,
                "label",
                &Subject::from(&column.export.r#ref()),
            )?;
        }
        if unit.rows.is_empty() {
            return w.syntax(" WHERE FALSE", "values_empty", &reference);
        }
        w.syntax(" FROM (", "values_open", &reference)?;
    }
    w.syntax("VALUES ", "values", &reference)?;
    for (index, row) in unit.rows.iter().enumerate() {
        if index > 0 {
            w.syntax(", ", "values_row_separator", &reference)?;
        }
        let open = if family == "postgres" { "(" } else { "ROW(" };
        w.syntax(open, "values_row_open", &reference)?;
        if row.len() != unit.columns.len() {
            return Err(unrenderable("VALUES row width"));
        }
        for (position, (column, value)) in unit.columns.iter().zip(row).enumerate() {
            let subject = Subject::from(&column.source.r#ref());
            if position > 0 {
                w.syntax(", ", "separator", &subject)?;
            }
            let tag = column.realization.tag.as_str();
            w.syntax("CAST(", "anchor_open", &subject)?;
            let token = valuing::cell_token(tag, &valuing::literal(value), family);
            w.emit(&token, "literal", tag, &subject)?;
            let suffix = parameters::anchor_suffix(&column.physical, None)?;
            w.syntax(&suffix, "anchor_close", &subject)?;
        }
        w.syntax(")", "values_row_close", &reference)?;
    }
    if unit.r#final {
        w.syntax(") AS ", "values_close", &reference)?;
        w.identifier(&unit.scope.name, "values_alias", &reference)?;
        w.syntax(" (", "values_columns_open", &reference)?;
        for (position, column) in unit.columns.iter().enumerate() {
            let subject = Subject::from(&column.source.r#ref());
            if position > 0 {
                w.syntax(", ", "separator", &subject)?;
            }
            w.identifier(&format!("c{position}"), "values_column_alias", &subject)?;
        }
        w.syntax(")", "values_columns_close", &reference)?;
    }
    Ok(())
}

/// py: `_project/project_sql_emission_rendering.py:1998`: one table-function CTE body, its
/// column read from the qualified call.
pub fn _function_select(w: &mut _Writer<'_>, unit: &ValuesBody) -> Raises<()> {
    let reference = Subject::from(&unit.body.r#ref());
    let [column] = unit.columns.as_slice() else {
        return Err(unrenderable("table function width"));
    };
    let subject = Subject::from(&column.source.r#ref());
    let binding = unit.scope.name.as_str();
    w.syntax("SELECT ", "select", &reference)?;
    w.identifier(binding, "function_scope", &subject)?;
    w.syntax(".", "function_qualifier", &subject)?;
    w.identifier(binding, "function_column", &subject)?;
    w.syntax(" FROM ", "from", &reference)?;
    w.syntax(valuing::SERIES_FUNCTION, "function", &reference)?;
    w.syntax("(", "function_open", &reference)?;
    for (position, value) in unit.arguments.iter().enumerate() {
        if position > 0 {
            w.syntax(", ", "separator", &reference)?;
        }
        w.syntax("CAST(", "anchor_open", &reference)?;
        let token = parameters::scalar_token("Int", &PyValue::Int((*value).into()), "postgres");
        w.emit(&token, "literal", "Int", &reference)?;
        let suffix = parameters::anchor_suffix(valuing::SERIES_PHYSICAL, None)?;
        w.syntax(&suffix, "anchor_close", &reference)?;
    }
    w.syntax(") AS ", "function_close", &reference)?;
    w.identifier(binding, "function_alias", &reference)?;
    w.syntax("(", "function_columns_open", &reference)?;
    w.identifier(binding, "function_column_alias", &subject)?;
    w.syntax(")", "function_columns_close", &reference)
}

/// py: `_project/project_sql_emission_rendering.py:2039`
pub fn _unit_select(w: &mut _Writer<'_>, unit: &Unit) -> Raises<()> {
    match unit {
        Unit::Join(unit) => _join_select(w, unit),
        Unit::Result(unit) => _result_select(w, unit),
        Unit::Set(unit) => _set_select(w, unit),
        Unit::Values(unit) => _values_select(w, unit),
        Unit::Row(unit) => _row_select(w, unit),
    }?;
    if w.stored.contains(unit) {
        // MySQL's largest LIMIT keeps every row, and MySQL merges no relation with a LIMIT.
        w.syntax(
            " LIMIT 18446744073709551615",
            "every_row",
            &unit_subject(unit)?,
        )?;
    }
    Ok(())
}

fn unit_subject(unit: &Unit) -> Raises<Subject> {
    let block = unit
        .checked_block_ref()
        .ok_or_else(|| unrenderable("result boundary"))?;
    Ok(Subject::from(&block))
}

/// Each input of a JOIN, whether the JOIN NULL-extends it, and the columns that it publishes.
#[allow(clippy::type_complexity)] // the three facts of each side
fn join_sides(join: &JoinBody) -> [(&Arc<JoinInput>, bool, Vec<&Arc<JoinColumn>>); 2] {
    use AuthoredJoinKind::{Full, Left, Right};
    let (left, right) = &join.inputs;
    [
        (left, matches!(join.kind(), Right | Full)),
        (right, matches!(join.kind(), Left | Full)),
    ]
    .map(|(input, extended)| {
        let own = |column: &&Arc<JoinColumn>| {
            (column.scope.as_ref()).is_some_and(|scope| Arc::ptr_eq(scope, &input.symbol))
        };
        let columns = (join.columns.iter())
            .filter_map(|column| match column {
                JoinOutput::Column(column) => Some(column),
                _ => None,
            })
            .filter(own)
            .collect();
        (input, extended, columns)
    })
}

/// The units that MySQL may merge into the NULL-extended side of an outer JOIN, at once or through
/// another such unit. It merges no UNION ALL, grouping, window, DISTINCT or LIMIT.
fn nullable_units(units: &[Unit]) -> HashSet<Unit> {
    let mut pending = Vec::new();
    for unit in units {
        if let Unit::Join(join) = unit {
            let sides = join_sides(join).into_iter();
            pending
                .extend(sides.filter_map(|(i, extended, _)| extended.then(|| i.producer.clone())));
        }
    }
    let mut found = HashSet::new();
    while let Some(producer) = pending.pop() {
        let Producer::Unit(unit) = producer else {
            continue;
        };
        let inputs = match &unit {
            Unit::Row(body) if body.aggregation.is_none() && body.window.is_none() => {
                match &body.scan {
                    Scan::Named(scan) => vec![Producer::Unit(scan.body.clone())],
                    Scan::Stage(scan) => vec![Producer::Unit(Unit::Row(scan.body.clone()))],
                    Scan::Join(scan) => vec![Producer::Unit(Unit::Join(scan.body.clone()))],
                    Scan::Result(scan) => vec![Producer::Unit(Unit::Row(scan.body.clone()))],
                    Scan::Source(_) => Vec::new(),
                }
            }
            Unit::Result(body) if body.distinct.is_none() && body.limit.is_none() => {
                vec![Producer::Unit(Unit::Row(body.scan.body.clone()))]
            }
            Unit::Join(join) if join.kind() != AuthoredJoinKind::Full => {
                let (left, right) = &join.inputs;
                let mut inputs = vec![left.producer.clone()];
                // The right input of a semi JOIN stands in its subquery.
                if join.membership.is_none() {
                    inputs.push(right.producer.clone());
                }
                inputs
            }
            _ => continue,
        };
        if found.insert(unit) {
            pending.extend(inputs);
        }
    }
    found
}

/// The LATERAL bodies without LIMIT that MySQL does not merge into their JOIN, as a column reads
/// both a field and a subquery. It pushes the conditions of a reader into them.
fn unmerged_lets(units: &[Unit]) -> HashSet<Unit> {
    let mixed = |column: &RowColumn| {
        let RowColumn::Value(column) = column else {
            return false;
        };
        let nodes = rows::rendered_value_nodes(&column.value);
        let has = |wanted: fn(&RowValue) -> bool| nodes.iter().any(wanted);
        has(|node| matches!(node, RowValue::SQLBlockRead(_)))
            && has(|node| {
                matches!(
                    node,
                    RowValue::SQLStageReference(_) | RowValue::SQLCapturedReference(_)
                )
            })
    };
    (units.iter())
        .filter_map(|unit| match unit {
            Unit::Join(join) => lateral_body(join),
            _ => None,
        })
        .filter(|body| {
            let levels = inline_chain(body);
            !limited(body)
                && (levels.iter())
                    .any(|unit| matches!(unit, Unit::Row(u) if u.columns.iter().any(mixed)))
        })
        .cloned()
        .collect()
}

/// The let body that a JOIN reads LATERAL.
fn lateral_body(join: &JoinBody) -> Option<&Unit> {
    match &join.inputs.1.producer {
        Producer::Unit(unit) if inline_body(unit) => Some(unit),
        _ => None,
    }
}

fn limited(unit: &Unit) -> bool {
    matches!(unit, Unit::Result(body) if body.limit.is_some())
}

/// Blocker details of `mysql_repeated_read`.
pub const MYSQL_STORED_READ_TWICE: &str = "mysql_stored_relation_read_twice";
pub const MYSQL_EVERY_ROW_READ_TWICE: &str = "mysql_every_row_relation_read_twice";

/// Whether MySQL stores a CTE unit in a temporary table instead of merging it into its readers:
/// None when it merges it, else whether the table can hold more than one row. `limited` is a
/// unit that ends in `every_row`.
fn mysql_stored(unit: &Unit, limited: bool) -> Option<bool> {
    let subquery = |column: &RowColumn| {
        let RowColumn::Value(column) = column else {
            return false;
        };
        rows::value_nodes(&column.value)
            .iter()
            .any(|node| matches!(node, RowValue::SQLBlockRead(_)))
    };
    let summed = |column: &RowColumn| matches!(column, RowColumn::Window(c) if c.function == "sum");
    match unit {
        _ if limited => Some(true),
        // One row whatever it reads: r4-memmin2b.out, right under every accelerant.
        Unit::Row(body) if body.aggregation.as_ref().is_some_and(|a| a.keys.is_empty()) => {
            Some(false)
        }
        // A MySQL SUM window stands in a derived table of its own, and MySQL merges its CTE:
        // b-marker-r4check/out/acc-sum.jsonl, right under every accelerant.
        Unit::Row(body) => (body.aggregation.is_some()
            || body.window.is_some() && !body.columns.iter().any(summed)
            || body.columns.iter().any(subquery))
        .then_some(true),
        Unit::Result(body) => (body.distinct.is_some() || body.limit.is_some()).then_some(true),
        Unit::Join(join) => (join.kind() == AuthoredJoinKind::Full).then_some(true),
        Unit::Set(_) => Some(true),
        // No row: r4-memmin2b.out, right under every accelerant.
        Unit::Values(body) => Some(!body.rows.is_empty()),
    }
}

/// What a MySQL statement's tokens say of its CTEs: the CTEs that each body reads, by name or
/// by a copy of its SQL, the final body last; the CTEs that end in `every_row`; the CTEs whose
/// SQL stands in a copy; the bodies that hold a parameter; and those that pick among tied rows.
struct Reads {
    reads: Vec<Vec<usize>>,
    limited: HashSet<usize>,
    copied: HashSet<usize>,
    parameters: HashSet<usize>,
    tied: HashSet<usize>,
}

/// The window functions whose values depend on the order of tied rows: two computations of a
/// relation with one, or with a ROWS frame, can differ.
pub const MYSQL_TIED_WINDOWS: &[&str] = &[
    "ROW_NUMBER(",
    "NTILE(",
    "LAG(",
    "LEAD(",
    "FIRST_VALUE(",
    "LAST_VALUE(",
    "NTH_VALUE(",
];

fn reads_of(ctes: &[Unit], sql: &[u8], events: &[Arc<RenderingEvent>]) -> Reads {
    let names: HashMap<&str, usize> = (ctes.iter().enumerate())
        .filter_map(|(i, unit)| Some((unit.symbol()?.name.as_str(), i)))
        .collect();
    let named = |event: &RenderingEvent| {
        let text = sql.get(event.start as usize..event.end as usize)?;
        let text = std::str::from_utf8(text).ok()?;
        names.get(text.trim_matches('`')).copied()
    };
    let blocks: Vec<_> = ctes.iter().map(|unit| unit_subject(unit).ok()).collect();
    let last = ctes.len();
    let mut found = Reads {
        reads: vec![Vec::new(); last + 1],
        limited: HashSet::new(),
        copied: HashSet::new(),
        parameters: HashSet::new(),
        tied: HashSet::new(),
    };
    let text = |event: &RenderingEvent| sql.get(event.start as usize..event.end as usize);
    let (mut body, mut previous) = (last, "");
    for event in events {
        match event.role.as_str() {
            "cte_name" => body = named(event).unwrap_or(last),
            "with_body" => body = last,
            "cte_body_close" if previous == "every_row" => {
                found.limited.insert(body);
            }
            "copy_open" => {
                let copy = blocks
                    .iter()
                    .position(|b| b.as_ref() == Some(&event.subject));
                found.reads[body].extend(copy);
                found.copied.extend(copy);
            }
            role if event.kind == "identifier" && role.ends_with("_reference") => {
                found.reads[body].extend(named(event));
            }
            _ if event.kind == "parameter" => {
                found.parameters.insert(body);
            }
            // An authored LIMIT, a window over the order of tied rows or a frame that counts rows.
            "limit" => {
                found.tied.insert(body);
            }
            "window_open" | "window_frame_unit"
                if text(event).is_some_and(|t| {
                    MYSQL_TIED_WINDOWS.iter().any(|w| t == w.as_bytes()) || t.starts_with(b"ROWS")
                }) =>
            {
                found.tied.insert(body);
            }
            _ => {}
        }
        previous = event.role.as_str();
    }
    found
}

/// The CTEs that a body reads, at once or through the CTEs that it reads, and itself.
fn reach(reads: &[Vec<usize>], from: usize) -> HashSet<usize> {
    let (mut found, mut pending) = (HashSet::from([from]), vec![from]);
    while let Some(body) = pending.pop() {
        pending.extend(reads[body].iter().filter(|&&read| found.insert(read)));
    }
    found
}

/// The CTEs of a MySQL statement, written without copies, that the statement reads through
/// copies of their SQL instead: each CTE that MySQL stores in one temporary table, which can
/// hold more than one row, and that the statement reads twice once MySQL has merged the other
/// CTEs into their readers (a read through a merged CTE counts once for each read of it). Once
/// that table leaves memory MySQL 8.4.12 loses rows of the second read; two copies, which MySQL
/// computes and stores apart, were right where it lost them. A copy's own reads count once for
/// each copy, so the CTEs it reads may need copies too. Admitted, each measured right under
/// every accelerant at about twice the time at most (files of the lane's evidence directory):
/// two reads of a grouped, DISTINCT, windowed, set, VALUES, FULL JOIN or subquery-output
/// relation, or of one with Pietto's LIMIT, as both arms of a FULL JOIN, a self JOIN, two set
/// operands or two reads of a merged relation: r5/memmin-limit.json, r5/corpus-limit-*.jsonl;
/// copies of copies: r5/memmin-limit.json (chain); the time: r5/cost-limit.json, r5/limit1.json.
fn mysql_copies(units: &[Unit], w: &_Writer<'_>) -> HashSet<Unit> {
    let Some((_, ctes)) = units.split_last() else {
        return HashSet::new();
    };
    let found = reads_of(ctes, &w.chunks, &w.events);
    let stored = |i: usize| mysql_stored(&ctes[i], found.limited.contains(&i));
    let copyable = |i: usize| {
        // Two computations of a relation that picks among tied rows may pick other rows.
        let tied = reach(&found.reads, i)
            .iter()
            .any(|j| found.tied.contains(j));
        !tied
            && match &ctes[i] {
                // INTERSECT and EXCEPT copies lose rows too: r4-matrix-b.json.
                Unit::Set(set) => set.kind == SetOperationKind::Union,
                // A placeholder binds one value once.
                _ => !found.parameters.contains(&i),
            }
    };
    let (mut times, mut copied) = (vec![0usize; ctes.len() + 1], HashSet::new());
    times[ctes.len()] = 1;
    for reader in (0..=ctes.len()).rev() {
        // Two copies cost about twice the shared table at most, three up to 3.3 times: r5/cost-limit.json.
        if reader < ctes.len()
            && times[reader] == 2
            && stored(reader) == Some(true)
            && copyable(reader)
        {
            copied.insert(reader);
        }
        let once = reader == ctes.len() || stored(reader).is_some() && !copied.contains(&reader);
        let each = if once {
            times[reader].min(1)
        } else {
            times[reader]
        };
        for &read in &found.reads[reader] {
            times[read] = (times[read] + each).min(3);
        }
    }
    copied.into_iter().map(|i| ctes[i].clone()).collect()
}

/// The first CTE of a MySQL statement that MySQL stores in one temporary table, which can hold
/// more than one row, and that the statement reads more than once once MySQL has merged the
/// other CTEs into their readers (a read through a merged CTE counts once for each read of it),
/// with the blocker detail and the JOIN that reads it. Once that table leaves memory, MySQL
/// 8.4.12 loses rows of such reads or fails (r4-memmin2.out, r4-corpus-*.jsonl, REPORT.md). A
/// copy is a read where it stands, and a CTE that copies stand for is read nowhere else.
pub fn mysql_repeated_read(
    units: &[Unit],
    rendered: &RenderedSQL,
) -> Option<(Unit, &'static str, Option<Arc<JoinBody>>)> {
    let (_, ctes) = units.split_last()?;
    let found = reads_of(ctes, &rendered.sql, &rendered.events);
    let stored = |i: usize| mysql_stored(&ctes[i], found.limited.contains(&i));
    // Readers follow what they read; two reads are enough to refuse.
    let mut times = vec![0usize; ctes.len() + 1];
    times[ctes.len()] = 1;
    for reader in (0..=ctes.len()).rev() {
        let each = if found.copied.contains(&reader) {
            0
        } else if reader == ctes.len() || stored(reader).is_some() {
            times[reader].min(1)
        } else {
            times[reader]
        };
        for &read in &found.reads[reader] {
            times[read] = (times[read] + each).min(2);
        }
    }
    let twice = (0..ctes.len())
        .find(|&i| times[i] > 1 && stored(i) == Some(true) && !found.copied.contains(&i))?;
    // The first JOIN that reads it, at once or through merged CTEs.
    let reaches = |reader: usize| {
        let mut pending = found.reads[reader].clone();
        while let Some(read) = pending.pop() {
            if read == twice {
                return true;
            }
            if stored(read).is_none() {
                pending.extend(&found.reads[read]);
            }
        }
        false
    };
    let join = (units.iter().enumerate()).find_map(|(i, unit)| match unit {
        Unit::Join(join) if reaches(i) => Some(join.clone()),
        _ => None,
    });
    let detail = if found.limited.contains(&twice) {
        MYSQL_EVERY_ROW_READ_TWICE
    } else {
        MYSQL_STORED_READ_TWICE
    };
    Some((ctes[twice].clone(), detail, join))
}

/// What the NULL-extended inputs of a MySQL statement's JOINs need. MySQL computes a value of a
/// relation that it merges where the value is read, so for a missing row too, and a constant value
/// once for the whole statement. The map gives the port of each published value a column of the same
/// input that is NULL only for a missing row; the set holds the relations without such a column.
/// Such a relation ends in a LIMIT, so MySQL stores it, and the map takes its outputs as stored,
/// as it takes those of the LATERAL bodies that end in the same LIMIT (`unmerged_lets`), which
/// the set holds too.
fn null_extensions(
    ast: &Ast,
    units: &[Unit],
    merged: &HashSet<Unit>,
) -> (HashMap<PlanRef, Arc<StageColumn>>, HashSet<Unit>) {
    let (_, mut stored) = extension_pass(ast, units, merged, &HashSet::new());
    stored.extend(unmerged_lets(units));
    let (markers, _) = extension_pass(ast, units, merged, &stored);
    (markers, stored)
}

/// `null_extensions` with the outputs of the `limited` relations taken as stored.
fn extension_pass(
    ast: &Ast,
    units: &[Unit],
    merged: &HashSet<Unit>,
    limited: &HashSet<Unit>,
) -> (HashMap<PlanRef, Arc<StageColumn>>, HashSet<Unit>) {
    use crate::py::ResultColumnOrResultGroupColumn as R;
    // The terminal that a column of a merged relation passes on, None for a value.
    let mut sources = HashMap::new();
    let mut pass = |column: &StageColumn, read: Option<&StageColumn>| {
        let read = read.map(|read| read.terminal.clone());
        sources.insert(column.terminal.clone(), read);
    };
    for unit in merged.difference(limited) {
        match unit {
            Unit::Row(body) => body.columns.iter().for_each(|column| match column {
                RowColumn::Carry(c) => pass(&c.column, Some(&c.read)),
                RowColumn::Value(c) => match &c.value {
                    RowValue::SQLStageReference(read) => pass(&c.column, Some(&read.column)),
                    _ => pass(&c.column, None),
                },
                _ => {}
            }),
            Unit::Result(body) => body.columns.iter().for_each(|column| {
                if let R::ResultColumn(c) = column {
                    pass(&c.column, Some(&c.read));
                }
            }),
            Unit::Join(join) => {
                let kept = join_sides(join)
                    .into_iter()
                    .filter(|(_, extended, _)| !extended);
                (kept.flat_map(|(_, _, columns)| columns))
                    .for_each(|c| pass(&c.column, Some(&c.read)));
            }
            Unit::Set(_) | Unit::Values(_) => {}
        }
    }
    let value = |column: &StageColumn| {
        let mut terminal = &column.terminal;
        loop {
            match sources.get(terminal) {
                Some(Some(read)) => terminal = read,
                source => return source.is_some(),
            }
        }
    };
    let (mut markers, mut stored) = (HashMap::new(), HashSet::new());
    for unit in units {
        let Unit::Join(join) = unit else { continue };
        for (input, extended, columns) in join_sides(join) {
            let (values, columns): (Vec<_>, Vec<_>) =
                columns.into_iter().partition(|c| value(&c.read));
            if !extended || values.is_empty() {
                continue;
            }
            // The ports that are not NULL in a matched row. A FULL JOIN also keeps the other rows.
            let matched = if join.kind() == AuthoredJoinKind::Full {
                HashSet::new()
            } else {
                let kind = AuthoredJoinKind::Inner;
                null_rejected_ports(ast, kind, &join.equalities, join.predicate.as_ref())
            };
            let declared =
                |c: &&&Arc<JoinColumn>| c.read.realization().nullable == BoolOrStr::Bool(false);
            // MySQL reads a column of the ON anyway.
            let marker = (columns.iter())
                .find(|c| matched.contains(&c.r#match.r#ref()))
                .or_else(|| columns.iter().find(declared));
            if let Some(marker) = marker {
                markers.extend((values.iter()).map(|c| (c.r#match.r#ref(), marker.read.clone())));
            } else if let Producer::Unit(unit) = &input.producer {
                stored.insert(unit.clone());
            }
        }
    }
    (markers, stored)
}

/// The ordered CTE units, then the selected body, under one `WITH`.
fn render_units(w: &mut _Writer<'_>, units: &[Unit]) -> Raises<()> {
    let (final_body, cte_units) = units
        .split_last()
        .ok_or_else(|| unrenderable("empty query"))?;
    if w.family() == "mysql" {
        w.nullable = nullable_units(units);
        (w.markers, w.stored) = null_extensions(w.ast, units, &w.nullable);
    }
    if !cte_units.is_empty() {
        let scope = w.scope()?;
        w.syntax("WITH ", "with", &scope)?;
        for (index, unit) in cte_units.iter().enumerate() {
            let reference = unit_subject(unit)?;
            if index > 0 {
                w.syntax(", ", "cte_separator", &reference)?;
            }
            let symbol = unit.symbol().ok_or_else(|| unrenderable("CTE symbol"))?;
            w.identifier(&symbol.name, "cte_name", &reference)?;
            w.syntax(" (", "cte_columns_open", &reference)?;
            _cte_columns(w, unit)?;
            w.syntax(") AS (", "cte_body_open", &reference)?;
            w.outer = w.nullable.contains(unit);
            _unit_select(w, unit)?;
            w.syntax(")", "cte_body_close", &reference)?;
        }
        w.syntax(" ", "with_body", &unit_subject(final_body)?)?;
        w.outer = false;
    }
    _unit_select(w, final_body)
}

/// `render_units`, written again with MySQL's copies when the statement needs them.
fn render_all<'a>(make: impl Fn() -> _Writer<'a>, units: &[Unit]) -> Raises<_Writer<'a>> {
    let mut w = make();
    render_units(&mut w, units)?;
    // Test seam: the verifier refuses copies other than these.
    #[cfg(feature = "forge-hooks")]
    let mysql_copies = crate::_project::forge_hooks::hook::<
        for<'b> fn(&[Unit], &_Writer<'b>) -> HashSet<Unit>,
    >("emission.mysql_copies")
    .unwrap_or(mysql_copies);
    let copied = if w.family() == "mysql" {
        mysql_copies(units, &w)
    } else {
        HashSet::new()
    };
    if copied.is_empty() {
        return Ok(w);
    }
    let mut w = make();
    w.copied = copied;
    render_units(&mut w, units)?;
    Ok(w)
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
            let w = render_all(|| _Writer::new(ast, &query.request), &query.bodies)?;
            w.rendered(A::SQLRowQuery(query.clone()))
        }
        Q::CompiledSQLQuery(query) => {
            let w = render_all(|| _Writer::compiled(ast, &query.request), query.bodies())?;
            w.rendered(A::CompiledSQLQuery(query.clone()))
        }
    }
}

/// py: `_project/project_sql_emission_rendering.py:2074`: one Unnest right input: one call
/// per array of the left group, zipped by position, then its alias and column aliases.
pub fn _unnest_rows(w: &mut _Writer<'_>, item: &JoinInput) -> Raises<()> {
    let reference = Subject::from(&item.original.r#ref());
    let Producer::Unnest(producer) = &item.producer else {
        return Err(unrenderable("unnest producer"));
    };
    let unnest = Subject::from(&producer.unnest.r#ref());
    let source = Subject::from(&producer.unnest.source_ref());
    w.syntax("LATERAL ROWS FROM (", "unnest_rows_open", &reference)?;
    for (index, array) in producer.arrays.iter().enumerate() {
        if index > 0 {
            w.syntax(", ", "separator", &unnest)?;
        }
        w.syntax(
            &format!("{}(", unnesting::FUNCTION),
            "unnest_function",
            &unnest,
        )?;
        w.identifier(&producer.scope.name, "unnest_scope", &source)?;
        w.syntax(".", "qualifier", &source)?;
        w.identifier(array, "unnest_array", &source)?;
        w.syntax(")", "unnest_function_close", &unnest)?;
    }
    w.syntax(")", "unnest_rows_close", &reference)?;
    w.syntax(" AS ", "join_alias", &reference)?;
    w.identifier(&item.symbol.name, "join_scope", &reference)?;
    w.syntax(" (", "unnest_columns_open", &reference)?;
    for (index, column) in producer.columns.iter().enumerate() {
        if index > 0 {
            w.syntax(", ", "separator", &reference)?;
        }
        let terminal = Subject::from(&column.column.terminal);
        w.identifier(&column.column.name, "unnest_column", &terminal)?;
    }
    w.syntax(")", "unnest_columns_close", &reference)
}

/// py: `_project/project_sql_emission_rendering.py:2100`: one JOIN input relation reference,
/// then its generated alias; a capturing let is its own LATERAL derived relation.
pub fn _join_relation(w: &mut _Writer<'_>, item: &JoinInput) -> Raises<()> {
    let reference = Subject::from(&item.original.r#ref());
    match &item.producer {
        Producer::Unnest(_) => return _unnest_rows(w, item),
        Producer::Source(bound) => {
            let relation = Subject::from(
                item.source
                    .as_ref()
                    .ok_or_else(|| unrenderable("JOIN source"))?,
            );
            w.identifier(&bound.namespace, "join_namespace", &relation)?;
            w.syntax(".", "join_qualifier", &relation)?;
            w.identifier(&bound.name, "join_relation", &relation)?;
        }
        Producer::Unit(unit) if inline_body(unit) => {
            w.syntax("LATERAL (", "lateral_open", &reference)?;
            _unit_select(w, unit)?;
            w.syntax(")", "lateral_close", &reference)?;
        }
        Producer::Unit(unit) => w.unit_read(unit, "join_reference", &reference)?,
    }
    w.syntax(" AS ", "join_alias", &reference)?;
    w.identifier(&item.symbol.name, "join_scope", &reference)?;
    match &item.producer {
        Producer::Unit(unit) if !inline_body(unit) => w.copy_columns(unit),
        _ => Ok(()),
    }
}

/// py: `_project/project_sql_emission_rendering.py:2123`: every effective condition
/// component, each in its own role.
pub fn _join_condition(w: &mut _Writer<'_>, unit: &JoinBody) -> Raises<()> {
    let mut written = 0;
    for item in &unit.equalities {
        let reference = Subject::from(&item.original.r#ref());
        if written > 0 {
            w.syntax(" AND ", "equality_separator", &reference)?;
        }
        let start = w.offset;
        w.syntax("(", "equality_open", &reference)?;
        for (index, (scope, port, read)) in [
            (&item.left_scope, &item.left_port, &item.left),
            (&item.right_scope, &item.right_port, &item.right),
        ]
        .into_iter()
        .enumerate()
        {
            if index > 0 {
                w.syntax(" = ", "equality_operator", &reference)?;
            }
            let scope = scope
                .as_ref()
                .ok_or_else(|| unrenderable("JOIN equality scope"))?;
            w.identifier(&scope.name, "equality_scope", &Subject::from(port))?;
            w.syntax(".", "equality_qualifier", &reference)?;
            w.identifier(
                &read.name,
                "equality_column",
                &Subject::from(&read.terminal),
            )?;
        }
        w.syntax(")", "equality_close", &reference)?;
        w.enclose("relationship_equality", &reference, start);
        written += 1;
    }
    if let Some(predicate) = &unit.predicate {
        if written > 0 {
            let on = unit.on().ok_or_else(|| unrenderable("JOIN predicate"))?;
            w.syntax(" AND ", "condition_separator", &Subject::from(&on))?;
        }
        w.condition(predicate, "")?;
        written += 1;
    }
    if written == 0 {
        return Err(Raised::value_error(
            "A rendered JOIN condition requires one component.",
        ));
    }
    Ok(())
}

/// The existence and membership tests that MySQL would make semijoins or antijoins, each with
/// whether it is a semijoin: each conjunct of a condition, once its NOTs are pushed in. Inside an
/// outer JOIN, MySQL 8.4 loses the other conditions of a semijoin, repeats the rows that match
/// more than once, or applies to the JOIN an equality that it takes from an antijoin.
fn semijoins(ast: &Ast, condition: &RowValue, negated: bool) -> Vec<(Arc<SQLBlockRead>, bool)> {
    match condition {
        RowValue::SQLBlockRead(read)
            if matches!(read.kind.as_str(), "exists" | "in" | "not_in") =>
        {
            vec![(read.clone(), negated == (read.kind == "not_in"))]
        }
        RowValue::SQLOperation(operation)
            if operation.kind == "not"
                || operation.kind == "logical"
                    && operation.original.operator(ast)
                        == Some(if negated { "or" } else { "and" }) =>
        {
            let negated = negated != (operation.kind == "not");
            (operation.operands.iter())
                .flat_map(|operand| semijoins(ast, operand, negated))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Whether a test reads no column of the row that it tests: its value, predicate and producer
/// read only its own relation and the relations of the tests inside it.
fn uncorrelated(read: &SQLBlockRead) -> bool {
    let values = read.operands.iter().chain(&read.predicate);
    !captures(&read.target.producer) && reads_only(&read.target.symbol, values)
}

/// Whether these values read no row but that of `own` and those of the tests inside them.
fn reads_only<'a>(own: &Arc<SQLSymbol>, values: impl Iterator<Item = &'a RowValue>) -> bool {
    let nodes: Vec<RowValue> = values.flat_map(rows::value_nodes).collect();
    let tests: Vec<&SQLBlockRead> = (nodes.iter())
        .filter_map(|node| match node {
            RowValue::SQLBlockRead(test) => Some(&**test),
            _ => None,
        })
        .collect();
    let read = |scope: &Arc<SQLSymbol>| {
        Arc::ptr_eq(scope, own)
            || (tests.iter()).any(|test| Arc::ptr_eq(scope, &test.target.symbol))
    };
    tests.iter().all(|test| !captures(&test.target.producer))
        && nodes.iter().all(|node| match node {
            RowValue::SQLStageReference(reference) => reference.scope.as_ref().is_some_and(read),
            RowValue::SQLCapturedReference(_) => false,
            _ => true,
        })
}

/// Whether a producer is a capturing let whose body reads a field of the row it captures.
fn captures(producer: &Producer) -> bool {
    matches!(producer, Producer::Unit(unit) if inline_body(unit)
        && (spliced_value_nodes(&inline_values(unit)).iter())
            .any(|node| matches!(node, RowValue::SQLCapturedReference(_))))
}

/// py: `_project/project_sql_emission_rendering.py:2151`: one JOIN occurrence's own SELECT:
/// explicit ordered published ports; a withheld nested port has no SELECT item.
pub fn _join_select(w: &mut _Writer<'_>, unit: &JoinBody) -> Raises<()> {
    if w.family() != "mysql" || unit.kind() != AuthoredJoinKind::Full {
        return join_arm(w, unit, unit.kind());
    }
    // Both arms refer to the same named inputs. No source query or
    // parameter is copied. UNION ALL preserves duplicate pairs and orphans.
    let reference = Subject::from(&unit.join.r#ref());
    let (port, key) = unit
        .mysql_full_left_key()
        .ok_or_else(|| unrenderable("MySQL FULL key"))?;
    let marker = w.markers.get(port).cloned();
    let key = marker.as_deref().unwrap_or(key);
    join_arm(w, unit, AuthoredJoinKind::Left)?;
    w.syntax(" UNION ALL ", "full_union", &reference)?;
    join_arm(w, unit, AuthoredJoinKind::Right)?;
    w.syntax(" WHERE ", "full_orphan", &reference)?;
    w.identifier(&unit.inputs.0.symbol.name, "full_key_scope", &reference)?;
    w.syntax(".", "full_key_qualifier", &reference)?;
    w.identifier(&key.name, "full_key_column", &Subject::from(&key.terminal))?;
    w.syntax(" IS NULL", "full_key_null", &reference)
}

/// MySQL pushes a LIMIT above a CROSS or INNER JOIN into the sort of its left input, and so counts
/// the left rows that the JOIN drops, unless a condition reads the right input. It keeps the
/// conditions of some lets inside: their JOIN tests a column of the let, and each row passes.
fn lateral_row(w: &mut _Writer<'_>, unit: &JoinBody) -> Raises<()> {
    let apart = lateral_body(unit).is_some_and(|body| limited(body) || w.stored.contains(body));
    if w.family() != "mysql" || unit.kind() == AuthoredJoinKind::Left || !apart {
        return Ok(());
    }
    let right = &unit.inputs.1;
    let Some(StageColumnOrNestedRead::StageColumn(column)) = right.columns.first() else {
        return Err(unrenderable("LATERAL column"));
    };
    let reference = Subject::from(&unit.join.r#ref());
    w.syntax(" WHERE NULLIF(", "lateral_row_open", &reference)?;
    for (text, role) in [
        (", ", "lateral_row_separator"),
        (") IS NULL", "lateral_row_close"),
    ] {
        w.identifier(&right.symbol.name, "lateral_row_scope", &reference)?;
        w.syntax(".", "lateral_row_qualifier", &reference)?;
        let terminal = Subject::from(&column.terminal);
        w.identifier(&column.name, "lateral_row_column", &terminal)?;
        w.syntax(text, role, &reference)?;
    }
    Ok(())
}

fn join_arm(w: &mut _Writer<'_>, unit: &JoinBody, kind: AuthoredJoinKind) -> Raises<()> {
    let reference = Subject::from(&unit.join.r#ref());
    let (left, right) = &unit.inputs;
    w.syntax("SELECT ", "select", &reference)?;
    let mut written = 0;
    for column in &unit.columns {
        let column = match column {
            JoinOutput::Withheld(_) => continue,
            JoinOutput::Group(group) => {
                if written > 0 {
                    w.syntax(", ", "separator", &Subject::from(&group.port().plan_ref()))?;
                }
                written += 1;
                let scope = group
                    .scope()
                    .ok_or_else(|| unrenderable("JOIN group scope"))?;
                let subject = Subject::from(&group.projection_port.plan_ref());
                let role = "join_column_scope";
                _carriers(w, &group.carriers, &scope.name, role, &subject, None)?;
                continue;
            }
            JoinOutput::Column(column) => column,
        };
        let port = Subject::from(&column.port.r#ref());
        if written > 0 {
            w.syntax(", ", "separator", &port)?;
        }
        written += 1;
        let scope = column
            .scope
            .as_ref()
            .ok_or_else(|| unrenderable("JOIN column scope"))?;
        let marker = w.markers.get(&column.r#match.r#ref()).cloned();
        if let Some(marker) = &marker {
            w.syntax("IF(", "null_extension_open", &port)?;
            w.identifier(&scope.name, "null_extension_scope", &port)?;
            w.syntax(".", "null_extension_qualifier", &port)?;
            w.identifier(
                &marker.name,
                "null_extension_column",
                &Subject::from(&marker.terminal),
            )?;
            w.syntax(" IS NULL, NULL, ", "null_extension_then", &port)?;
        }
        w.identifier(
            &scope.name,
            "join_column_scope",
            &Subject::from(&column.r#match.r#ref()),
        )?;
        w.syntax(".", "join_column_qualifier", &port)?;
        w.identifier(
            &column.read.name,
            "join_column",
            &Subject::from(&column.read.terminal),
        )?;
        if marker.is_some() {
            w.syntax(")", "null_extension_close", &port)?;
        }
        w.syntax(" AS ", "alias", &port)?;
        w.identifier(&column.label, "label", &port)?;
    }
    w.syntax(" FROM ", "from", &reference)?;
    _join_relation(w, left)?;
    let Some(membership) = unit.membership else {
        let kind = crate::_project::project_sql_emission_joins::NATIVE_KINDS(kind)
            .ok_or_else(|| unrenderable("JOIN kind"))?;
        w.syntax(&format!(" {kind} "), "join_kind", &reference)?;
        // MySQL merges the WHERE of a LATERAL input into the ON of its LEFT JOIN.
        let nullable = w.outer;
        w.outer = nullable
            || w.family() == "mysql"
                && matches!(
                    unit.kind(),
                    AuthoredJoinKind::Left | AuthoredJoinKind::Right
                );
        _join_relation(w, right)?;
        if unit.kind() != AuthoredJoinKind::Cross {
            w.syntax(" ON ", "join_on", &reference)?;
            _join_condition(w, unit)?;
        }
        w.outer = nullable;
        return lateral_row(w, unit);
    };
    // The test of a semi or anti JOIN; its own condition stands in the subquery. A semi JOIN
    // that reads no column of the left input is compared too, as `condition` compares such a
    // test.
    let outer = std::mem::take(&mut w.outer);
    let rowless = w.family() == "mysql"
        && unit.equalities.is_empty()
        && !captures(&right.producer)
        && reads_only(&right.symbol, unit.predicate.iter());
    let compared = outer || membership == "exists" && rowless;
    let open = match membership {
        "exists" if compared => " WHERE (EXISTS (",
        "exists" => " WHERE EXISTS (",
        _ if compared => " WHERE NOT (EXISTS (",
        _ => " WHERE NOT EXISTS (",
    };
    w.syntax(open, "membership_open", &reference)?;
    w.syntax("SELECT ", "membership_select", &reference)?;
    w.emit(SENTINEL, "literal", "membership_sentinel", &reference)?;
    w.syntax(" FROM ", "membership_from", &reference)?;
    _join_relation(w, right)?;
    w.syntax(" WHERE ", "correlation", &reference)?;
    _join_condition(w, unit)?;
    let close = if compared { ") = 1)" } else { ")" };
    w.syntax(close, "membership_close", &reference)
}

/// py: `_project/project_sql_emission_rendering.py:2204`: ordered JOIN units and their row
/// stages as one closed statement.
pub fn render_join_sql(
    ast: &Ast,
    query: &Arc<crate::_project::project_sql_emission_ast::SQLJoinQuery>,
) -> Raises<Arc<RenderedSQL>> {
    let w = render_all(|| _Writer::new(ast, &query.request), &query.units)?;
    w.rendered(crate::py::SQLSelectOrSQLRowQueryOrSQLJoinQuery::SQLJoinQuery(query.clone()))
}
