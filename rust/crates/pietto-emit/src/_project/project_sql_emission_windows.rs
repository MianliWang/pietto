//! Mirror of `pietto._project.project_sql_emission_windows` (`src/pietto/_project/project_sql_emission_windows.py`, 1795 lines; Pietto 191f0eed).
#![allow(clippy::mutable_key_type)] // plan objects hash by identity (their address), not by interior state
#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::new_without_default
)] // Python signatures kept (RS-6)
#![allow(
    clippy::should_implement_trait,
    clippy::wrong_self_convention,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names
)] // Python names kept (RS-6)

use std::collections::HashSet;
use std::sync::Arc;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{
    Ast, Expr, Id, NamedWindowDeclaration, NodeId, NullOrder, WindowFrameBound,
};
use pietto_plan::_project::project_sql_emission_parameters::{
    self as parameters, Original, OriginalRef, Parameter, PyValue, Uses,
};
use pietto_plan::_project::project_sql_plan::{
    ProjectSQLPlan, ProjectSQLPlanRef as Ref, ProjectSQLPort, ProjectSQLSelectBlock,
};
use pietto_plan::_project::project_sql_plan_expressions::{
    ProjectSQLCountRead, ProjectSQLStagePort,
};
use pietto_plan::_project::project_sql_plan_windows::{
    self as plan_windows, ProjectSQLWindow, ProjectSQLWindowArgument, ProjectSQLWindowPolicy,
    ProjectSQLWindowProjection, ProjectSQLWindowUse,
};
use pietto_project_core::_project::window_semantics::WindowDependencyRole;
use pietto_semantic::py::{
    LiteralExprOrParameterRefExpr, NameExprOrDottedNameExprOrLiteralExprOrParameterRefExpr,
};
use pietto_semantic::semantic::model::{EffectiveNullability, TypeKind, ValueTypeKind};
use pietto_semantic::semantic::window_semantics::{
    FrameSide, NavigationOffsetFact, NthValuePositionFact, ResolvedNamedWindowUse,
    ResolvedWindowFunctionModifiers, WindowFrameExclusion, WindowNthDirection, WindowNullTreatment,
    WindowOrderFieldBinding, WindowPartitionFieldBinding, frame_holds_its_row, frame_side,
    postgres_misreads_ties,
};
use pyvalue::PyInt;

use crate::_project::project_sql_emission_ast::{OrCompiled, SQLSymbol, problem as blocker};
use crate::_project::project_sql_emission_contract::{Blocker, PreparedEmission};
use crate::_project::project_sqlite_emission::_window_site;
use pietto_plan::_project::project_sql_plan_windows::CompiledWindowPolicy;
use pietto_project_core::moved::_project::project_query_block_ir::CompiledIRReference;

use crate::_project::project_sql_emission_aggregation as grouping;
use crate::_project::project_sql_emission_enums as enums;
use crate::_project::project_sql_emission_rows::{self as rows, Realization};
use crate::py::BoolOrStr;
use pietto_plan::_project::project_sql_plan::CompiledSQLPlan;
use pietto_project_base::_project::project_compiled_schema::{Address, SchemaError, Value};
use pietto_project_core::_project::project_completed_semantics::{_Compiled, _CompiledRecords};
use pietto_project_core::ports::WindowStatic;
use pietto_sql::sql::mysql_edges;

/// py: `_project/project_sql_emission_windows.py:36`
pub const SPELLING: &[(&str, &str)] = &[
    ("row_number", "ROW_NUMBER"),
    ("rank", "RANK"),
    ("dense_rank", "DENSE_RANK"),
    ("percent_rank", "PERCENT_RANK"),
    ("cume_dist", "CUME_DIST"),
    ("ntile", "NTILE"),
    ("lag", "LAG"),
    ("lead", "LEAD"),
    ("first_value", "FIRST_VALUE"),
    ("last_value", "LAST_VALUE"),
    ("nth_value", "NTH_VALUE"),
    ("sum", "SUM"),
    ("count", "COUNT"),
    ("avg", "AVG"),
    ("min", "MIN"),
    ("max", "MAX"),
];

/// py: `_project/project_sql_emission_windows.py:54`
pub const RANKING: &[&str] = &["row_number", "rank", "dense_rank"];

/// py: `_project/project_sql_emission_windows.py:55`
pub const DISTRIBUTION: &[&str] = &["percent_rank", "cume_dist", "ntile"];

/// py: `_project/project_sql_emission_windows.py:56`
pub const NAVIGATION: &[&str] = &["lag", "lead"];

/// py: `_project/project_sql_emission_windows.py:59`
pub const FRAME_VALUE: &[&str] = &["first_value", "last_value", "nth_value"];

/// py: `_project/project_sql_emission_windows.py:60`
pub const FRAME_INSENSITIVE: &[&str] = &[
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
    "lag",
    "lead",
];

/// py: `_project/project_sql_emission_windows.py:63`
pub const AGGREGATE: &[&str] = &["sum", "count", "avg", "min", "max"];

/// The accepted argument types are checked separately for each aggregate.
pub fn aggregate_target(family: &str, function: &str) -> bool {
    family == "postgres" || family == "mysql" && AGGREGATE.contains(&function)
}

/// py: `_project/project_sql_emission_windows.py:67`
pub const ARITY: &[(&str, &[i64])] = &[
    ("row_number", &[0, 0]),
    ("rank", &[0, 0]),
    ("dense_rank", &[0, 0]),
    ("percent_rank", &[0, 0]),
    ("cume_dist", &[0, 0]),
    ("ntile", &[1, 1]),
    ("lag", &[1, 3]),
    ("lead", &[1, 3]),
    ("first_value", &[1, 1]),
    ("last_value", &[1, 1]),
    ("nth_value", &[2, 2]),
    ("sum", &[1, 1]),
    ("count", &[0, 1]),
    ("avg", &[1, 1]),
    ("min", &[1, 1]),
    ("max", &[1, 1]),
];

/// py: `_project/project_sql_emission_windows.py:91`
pub const DEMAND_RULES: &[(&str, &str)] = &[
    ("window", "R14"),
    ("window_use", "R14"),
    ("window_argument", "R14"),
    ("window_policy", "R15"),
    ("window_projection", "R17"),
];

/// py: `_project/project_sql_emission_windows.py:101`
pub const FRAME_UNIT_TARGETS: &[(&str, &[&str])] = &[
    ("rows", &["postgres", "mysql"]),
    ("range", &["postgres", "mysql"]),
    // On MySQL only without an offset (`frame_problem`).
    ("groups", &["postgres", "mysql"]),
];

/// py: `_project/project_sql_emission_windows.py:106`
#[allow(non_snake_case)] // Python's table name (RS-6)
pub fn EXCLUSION_TARGETS(exclusion: WindowFrameExclusion) -> &'static [&'static str] {
    match exclusion {
        WindowFrameExclusion::NoOthers => &["postgres", "mysql"],
        WindowFrameExclusion::CurrentRow
        | WindowFrameExclusion::Group
        | WindowFrameExclusion::Ties => &["postgres"],
    }
}

/// py: `_project/project_sql_emission_windows.py:112`
pub const BOUND_SPELLING: &[(&str, &str)] = &[
    ("unbounded_preceding", "UNBOUNDED PRECEDING"),
    ("current_row", "CURRENT ROW"),
    ("unbounded_following", "UNBOUNDED FOLLOWING"),
];

/// py: `_project/project_sql_emission_windows.py:117`
pub const OFFSET_BOUNDS: &[(&str, &str)] = &[
    ("offset_preceding", "PRECEDING"),
    ("offset_following", "FOLLOWING"),
];

/// py: `_project/project_sql_emission_windows.py:118`
pub const UNIT_SPELLING: &[(&str, &str)] =
    &[("rows", "ROWS"), ("range", "RANGE"), ("groups", "GROUPS")];

/// The SQL word of a frame's unit. MySQL has no GROUPS: a frame without an offset holds the same
/// groups of peers as the RANGE frame of its bounds.
pub fn unit_spelling(family: &str, unit: &str) -> Option<&'static str> {
    let unit = match (family, unit) {
        ("mysql", "groups") => "range",
        _ => unit,
    };
    (UNIT_SPELLING.iter())
        .find(|(name, _)| *name == unit)
        .map(|(_, spelling)| *spelling)
}

/// py: `_project/project_sql_emission_windows.py:119`
#[allow(non_snake_case)] // Python's table name (RS-6)
pub fn EXCLUSION_SPELLING(exclusion: WindowFrameExclusion) -> Option<&'static str> {
    match exclusion {
        WindowFrameExclusion::NoOthers => None,
        WindowFrameExclusion::CurrentRow => Some("EXCLUDE CURRENT ROW"),
        WindowFrameExclusion::Group => Some("EXCLUDE GROUP"),
        WindowFrameExclusion::Ties => Some("EXCLUDE TIES"),
    }
}

/// py: `_project/project_sql_emission_windows.py:131`
pub const ORDER_TAGS: &[&str] = &[
    "Int",
    "Bool",
    "Text",
    "Decimal",
    "Timestamp",
    "Date",
    "Duration",
    "Instant",
    enums::TAG,
];

/// py: `_project/project_sql_emission_windows.py:134`
pub fn order_key_admitted(realization: &Realization, family: &str) -> bool {
    if realization.tag == "Float" {
        return rows::extended_expressions(family)
            && rows::float_carrier(realization, Some(family), true);
    }
    if realization.tag == "UUID" {
        return grouping::grouping_problem(realization).is_none();
    }
    ORDER_TAGS.contains(&realization.tag.as_str())
        && (!rows::TEMPORAL.contains(&realization.tag.as_str())
            || grouping::grouping_problem(realization).is_none())
}

/// py: `_project/project_sql_emission_windows.py:150`
pub fn partition_key_admitted(realization: &Realization, family: &str) -> bool {
    if realization.tag == "Float" {
        return rows::extended_expressions(family)
            && rows::float_carrier(realization, Some(family), true);
    }
    ORDER_TAGS.contains(&realization.tag.as_str())
        && !rows::TEMPORAL.contains(&realization.tag.as_str())
        || grouping::grouping_problem(realization).is_none()
}

/// py: `_project/project_sql_emission_windows.py:168`
pub const RANK_STORAGE: &[(&str, &str)] = &[("postgres", "pg_int8"), ("mysql", "my_bigint")];

/// py: `_project/project_sql_emission_windows.py:169`
pub const RANK_MAX: i64 = i64::MAX;

/// py: `_project/project_sql_emission_windows.py:172`
pub const I64_MIN: i64 = i64::MIN;

/// py: `_project/project_sql_emission_windows.py:173`
pub const I64_MAX: i64 = i64::MAX;

/// py: `_project/project_sql_emission_windows.py:174`
pub const BUCKET_REALIZATION: &[(&str, (&str, i64))] = &[
    ("postgres", ("pg_int4", (1 << 31) - 1)),
    ("mysql", ("my_bigint", i64::MAX)),
];

/// py: `_project/project_sql_emission_windows.py:178`
pub const FLOAT_STORAGE: &[(&str, &str)] = &[("postgres", "pg_float8"), ("mysql", "my_double")];

/// py: `_project/project_sql_emission_windows.py:182`
pub const PG_INT_ORDER: &[&str] = &["pg_int2", "pg_int4", "pg_int8"];

/// py: `_project/project_sql_emission_windows.py:183`
pub const I32_MIN: i64 = -(1 << 31);

/// py: `_project/project_sql_emission_windows.py:184`
pub const I32_MAX: i64 = (1 << 31) - 1;

/// `I32_MAX` as the builders read it: Python reads the module global at call time, so a test's
/// `monkeypatch.setattr(windowing, "I32_MAX", value)` moves these three reads and not the
/// `STRUCTURAL_COUNT_INTERVAL` table built at import.
fn i32_max() -> i64 {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<fn() -> i64>("windowing.I32_MAX") {
        return replaced();
    }
    I32_MAX
}

/// py: `_project/project_sql_emission_windows.py:189`
pub const MYSQL_DISPLAY: &[(&str, i64)] = &[("my_smallint", 6), ("my_int", 11), ("my_bigint", 20)];

/// py: `_project/project_sql_emission_windows.py:190`
pub const MYSQL_BIGINT_DISPLAY: i64 = 10;

/// py: `_project/project_sql_emission_windows.py:202`
pub const COUNT_ROLES: &[&str] = &["offset", "bucket", "position"];

/// py: `_project/project_sql_emission_windows.py:203`
pub const STRUCTURAL_COUNT_OBLIGATION: &str = "structural_count_interval";

/// py: `_project/project_sql_emission_windows.py:204`
pub const STRUCTURAL_COUNT_INTERVAL: &[((&str, &str), (i64, i64))] = &[
    (("postgres", "offset"), (0, I32_MAX)),
    (("postgres", "bucket"), (1, I32_MAX)),
    (("postgres", "position"), (1, I32_MAX)),
    (("mysql", "offset"), (0, I64_MAX)),
    (("mysql", "bucket"), (1, I64_MAX)),
    (("mysql", "position"), (1, I64_MAX)),
    (("postgres", SIGNED64), (0, I64_MAX)),
    (("mysql", SIGNED64), (0, I64_MAX)),
];

/// The role of a LIMIT or a frame offset in `STRUCTURAL_COUNT_INTERVAL`.
pub const SIGNED64: &str = "signed64";

/// py: `_project/project_sql_emission_windows.py:212`
pub const STRUCTURAL_COUNT_STORAGE: &[(&str, &str)] =
    &[("postgres", "pg_int4"), ("mysql", "my_signed_int")];

/// `STRUCTURAL_COUNT_STORAGE[family]`, or the int8 of a PostgreSQL LIMIT or frame offset.
pub fn count_storage(family: &str, role: &str) -> Option<&'static str> {
    if (family, role) == ("postgres", SIGNED64) {
        return Some("pg_int8");
    }
    (STRUCTURAL_COUNT_STORAGE.iter())
        .find(|(name, _)| *name == family)
        .map(|(_, kind)| *kind)
}

/// py: `_project/project_sql_emission_windows.py:214`
pub const BINDING_DEFAULT: &str = "binding";

/// py: `_project/project_sql_emission_windows.py:218`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ParameterStatic {
    pub nullable: bool,
}

/// `count_realization`'s type, the `forge-hooks` replacement's (`windowing.count_realization`).
#[cfg(feature = "forge-hooks")]
pub type CountRealization = fn(&str, &str, bool, Option<i64>) -> Option<Arc<Realization>>;

/// py: `_project/project_sql_emission_windows.py:225`
/// `value`: the one bound value when `bound` (None where Python's is not an int).
pub fn count_realization(
    family: &str,
    role: &str,
    bound: bool,
    value: Option<i64>,
) -> Option<Arc<Realization>> {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) =
        crate::_project::forge_hooks::hook::<CountRealization>("windowing.count_realization")
    {
        return replaced(family, role, bound, value);
    }
    let (low, high) = STRUCTURAL_COUNT_INTERVAL
        .iter()
        .find(|(key, _)| *key == (family, role))
        .expect("STRUCTURAL_COUNT_INTERVAL[family, role]")
        .1;
    let kind = count_storage(family, role).expect("STRUCTURAL_COUNT_STORAGE");
    let storage = rows::dict(&[("kind", kind)]);
    let range = |a: i64, b: i64| {
        let mut domain = rows::dict(&[("kind", "int_range")]);
        domain.insert("min".to_owned(), rows::str_value(&a.to_string()));
        domain.insert("max".to_owned(), rows::str_value(&b.to_string()));
        domain
    };
    if !bound {
        let mut result = Realization::new(
            "Int",
            storage,
            BoolOrStr::Bool(false),
            range(low, high),
            Some((low, high)),
        );
        result.binding = true;
        result.obligation = Some(STRUCTURAL_COUNT_OBLIGATION.to_owned());
        return Some(Arc::new(result));
    }
    let value = value.filter(|v| low <= *v && *v <= high)?;
    Some(Arc::new(Realization::new(
        "Int",
        storage,
        BoolOrStr::Bool(false),
        range(value, value),
        Some((value, value)),
    )))
}

/// py: `_project/project_sql_emission_windows.py:254`
/// (the same table as aggregation's)
pub use crate::_project::project_sql_emission_aggregation::VALUE_NULLABILITY;

/// py: `_project/project_sql_emission_windows.py:261`: one bounded scalar image for a debug
/// repr (`str`, `int`, `bool` or None print as themselves).
pub fn _scalar(value: Option<&str>) -> String {
    value.unwrap_or("None").to_owned()
}

/// py: `_project/project_sql_emission_windows.py:267`: the length of an exact tuple.
pub fn _count<T>(value: &[T]) -> usize {
    value.len()
}

/// py: `_project/project_sql_emission_windows.py:271`
pub fn _present<T>(value: Option<&T>) -> &'static str {
    if value.is_none() { "None" } else { "..." }
}

fn _bool(value: bool) -> &'static str {
    if value { "True" } else { "False" }
}

/// Python identity (`eq=False`) for the stage nodes.
macro_rules! identity {
    ($($t:ident),*) => {$(
        impl PartialEq for $t {
            fn eq(&self, other: &Self) -> bool {
                std::ptr::eq(self, other)
            }
        }
        impl Eq for $t {}
        impl std::hash::Hash for $t {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                std::ptr::hash(self, state)
            }
        }
    )*};
}

/// A column's plan window, or on the compiled path its `CompiledWindowSubject`.
pub type WindowObject = OrCompiled<ProjectSQLWindow, CompiledWindowSubject>;

/// py: `_project/project_sql_emission_windows.py:276`
/// One transported value's retained window provenance.
pub struct WindowOrigin {
    pub kind: String,
    pub window: WindowObject,
    pub result: rows::PlanRef,
    pub inputs: Vec<rows::PlanRef>,
    pub function: Option<String>,
    pub selected: bool,
    /// Never set by a builder (Python's default None).
    pub definition: Option<Arc<WindowDefinition>>,
    pub policy: Option<OrCompiled<ProjectSQLWindowPolicy, CompiledWindowPolicy>>,
}
impl WindowOrigin {
    /// py: line 294
    pub fn __repr__(&self) -> String {
        format!(
            "WindowOrigin(kind={}, function={}, selected={}, inputs=<{}>, window=..., result=..., \
             definition={}, policy={})",
            _scalar(Some(&self.kind)),
            _scalar(self.function.as_deref()),
            _bool(self.selected),
            _count(&self.inputs),
            _present(self.definition.as_ref()),
            _present(self.policy.as_ref()),
        )
    }
}

/// py: `_project/project_sql_emission_windows.py:306`
/// One realized argument: a pre-window read, an exact literal, or a header-parameter read.
pub struct WindowArgument {
    pub position: i64,
    pub role: String,
    pub read: Option<Arc<rows::StageColumn>>,
    pub literal: Option<String>,
    pub parameter: Option<Arc<rows::SQLParameterRead>>,
}
impl WindowArgument {
    /// py: line 316
    pub fn __repr__(&self) -> String {
        format!(
            "WindowArgument(position={}, role={}, literal={}, read={}, parameter={})",
            self.position,
            _scalar(Some(&self.role)),
            _scalar(self.literal.as_deref()),
            _present(self.read.as_ref()),
            _present(self.parameter.as_ref()),
        )
    }
}

/// py: `_project/project_sql_emission_windows.py:325`
/// One realized frame: its unit, its `(kind, SQL text)` bounds and its exclusion.
pub struct WindowFrameSpec {
    pub unit: String,
    pub start: (String, String),
    pub end: (String, String),
    pub exclusion: Option<WindowFrameExclusion>,
    /// The placeholders of the start and the end offset that header parameters give; such a
    /// bound's SQL text has no number.
    pub parameters: [Option<Arc<rows::SQLParameterRead>>; 2],
}
impl WindowFrameSpec {
    /// py: line 333
    pub fn __repr__(&self) -> String {
        format!(
            "WindowFrameSpec(unit={}, start={}, end={}, exclusion={})",
            _scalar(Some(&self.unit)),
            _scalar(Some(&self.start.0)),
            _scalar(Some(&self.end.0)),
            _present(self.exclusion.as_ref()),
        )
    }
}

/// py: `_project/project_sql_emission_windows.py:342`
pub struct WindowOrderItem {
    pub position: i64,
    pub read: Arc<rows::StageColumn>,
    pub direction: String,
    pub nulls: NullOrder,
    pub binding: OrCompiled<WindowOrderFieldBinding, CompiledWindowSubject>,
}
impl WindowOrderItem {
    /// py: line 351
    pub fn __repr__(&self) -> String {
        format!(
            "WindowOrderItem(position={}, direction={}, nulls={}, read=..., binding=...)",
            self.position,
            _scalar(Some(&self.direction)),
            _scalar(Some(self.nulls.value())),
        )
    }
}

/// Where an order record of a compiled artifact puts None.
pub fn compiled_nulls(value: &Value) -> Option<NullOrder> {
    match value {
        Value::Str(word) => NullOrder::from_value(word),
        _ => None,
    }
}

/// py: `_project/project_sql_emission_windows.py:360`
/// One realized OVER specification; `symbol` names its generated WINDOW definition.
#[derive(Clone)]
pub struct WindowSpecification {
    pub partitions: Vec<(
        OrCompiled<WindowPartitionFieldBinding, CompiledWindowSubject>,
        Arc<rows::StageColumn>,
    )>,
    pub orders: Vec<Arc<WindowOrderItem>>,
    pub frame: Option<Arc<WindowFrameSpec>>,
    pub symbol: Option<Arc<SQLSymbol>>,
    /// Never set by a builder (Python's default None).
    pub parent: Option<Arc<WindowSpecification>>,
}
impl WindowSpecification {
    /// The cast of an order key. An integer sorts alike without it, but MySQL computes the bounds of a
    /// RANGE frame in the type of the key.
    pub fn order_cast<'a>(&self, read: &'a rows::StageColumn) -> Option<rows::ReadCast<'a>> {
        let range = (self.frame.as_ref()).is_some_and(|frame| frame.unit == "range");
        match read.char_source() {
            Some(cast) if range && cast.whole() => Some(cast),
            _ => read.partition_cast(),
        }
    }
    /// Whether the window of a MySQL statement has no order and the frame that it has without one:
    /// all rows of its partition. MySQL computes that once where the text has no frame, and for
    /// each row again where it says `RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW`.
    pub fn whole_partition(&self, family: &str) -> bool {
        family == "mysql"
            && self.orders.is_empty()
            && self.frame.as_ref().is_some_and(|frame| {
                frame.unit != "rows"
                    && frame.start.0 == "unbounded_preceding"
                    && ["current_row", "unbounded_following"].contains(&frame.end.0.as_str())
                    && frame.exclusion.and_then(EXCLUSION_SPELLING).is_none()
            })
    }
    /// py: line 369
    pub fn __repr__(&self) -> String {
        format!(
            "WindowSpecification(partitions=<{}>, orders=<{}>, frame={}, symbol={}, parent={})",
            _count(&self.partitions),
            _count(&self.orders),
            _present(self.frame.as_ref()),
            _present(self.symbol.as_ref()),
            _present(self.parent.as_ref()),
        )
    }
}

/// py: `_project/project_sql_emission_windows.py:379`
/// One generated WINDOW definition of a retained named declaration.
pub struct WindowDefinition {
    pub index: i64,
    pub symbol: Arc<SQLSymbol>,
    pub label: String,
    pub specification: Arc<WindowSpecification>,
    pub named_use: OrCompiled<ResolvedNamedWindowUse, CompiledWindowSubject>,
}
impl WindowDefinition {
    /// py: line 388
    pub fn __repr__(&self) -> String {
        format!(
            "WindowDefinition(index={}, label={}, specification=..., named_use=...)",
            self.index,
            _scalar(Some(&self.label)),
        )
    }
}

/// py: `_project/project_sql_emission_windows.py:396`
/// One window occurrence: its own result column over its exact specification.
pub struct WindowColumn {
    pub ordinal: i64,
    pub export: grouping::StagePortObject,
    pub window: WindowObject,
    pub function: String,
    pub arguments: Vec<Arc<WindowArgument>>,
    pub specification: Arc<WindowSpecification>,
    pub inputs: Vec<rows::PlanRef>,
    pub symbol: Arc<SQLSymbol>,
    pub label: String,
    pub column: Arc<rows::StageColumn>,
    pub selected: bool,
    pub argument_cast: Option<String>,
    pub result_cast: Option<String>,
    pub guard: Option<FrameGuard>,
    /// Whether a `sum` can find nothing to add in a frame: its SQL gives 0 there.
    pub or_zero: bool,
}

/// What MySQL asks before the calls of a window whose frame leaves out the current row: whether a
/// row lies on that side of it (`frame_side`).
#[derive(Clone)]
pub struct FrameGuard {
    pub side: FrameSide,
    /// The guard's own placeholder of a header parameter that gives the frame's offset, which
    /// holds the current row at 0.
    pub parameter: Option<Arc<rows::SQLParameterRead>>,
}

impl WindowColumn {
    /// py: line 415
    pub fn __repr__(&self) -> String {
        format!(
            "WindowColumn(ordinal={}, function={}, selected={}, arguments=<{}>, inputs=<{}>, \
             specification=..., window=...)",
            self.ordinal,
            _scalar(Some(&self.function)),
            _bool(self.selected),
            _count(&self.arguments),
            _count(&self.inputs),
        )
    }
}

/// py: `_project/project_sql_emission_windows.py:426`
/// One realized window stage: its generated definitions and its result columns.
#[derive(Clone)]
pub struct WindowStage {
    pub r#ref: rows::PlanRef,
    pub definitions: Vec<Arc<WindowDefinition>>,
    pub columns: Vec<Arc<WindowColumn>>,
}
impl WindowStage {
    /// py: line 433
    pub fn __repr__(&self) -> String {
        format!(
            "WindowStage(definitions=<{}>, columns=<{}>, ref=...)",
            _count(&self.definitions),
            _count(&self.columns),
        )
    }
}

identity!(
    WindowOrigin,
    WindowArgument,
    WindowFrameSpec,
    WindowOrderItem,
    WindowSpecification,
    WindowDefinition,
    WindowColumn,
    WindowStage,
    WindowProjectionColumn
);
name_debug!(
    WindowOrigin,
    WindowArgument,
    WindowFrameSpec,
    WindowOrderItem,
    WindowSpecification,
    WindowDefinition,
    WindowColumn,
    WindowStage,
    WindowProjectionColumn
);

/// py: `_project/project_sql_emission_windows.py:440`
/// The retained identity name, never the authored spelling. (Python lets `effective`'s
/// exception escape: a panic here; a verified plan never raises it.)
pub fn function_identity(ast: &Ast, window: &ProjectSQLWindow) -> Option<String> {
    let effective = plan_windows::effective(&window.source)
        .unwrap_or_else(|raised| panic!("{}: {}", raised.class, raised.message));
    Some(ast.get(effective).identity.name.clone())
}

/// py: `_project/project_sql_emission_windows.py:448`: the exact typed blocker one
/// non-promised window identity keeps.
pub fn unsupported_function(function: Option<&str>) -> (&'static str, &'static str) {
    let _ = function;
    ("PIE-B1003", "window_function_not_admitted")
}

/// py: `_project/project_sql_emission_windows.py:454`: R16: IGNORE NULLS and FROM LAST stay
/// explicit non-support, never erased.
pub fn unsupported_modifier(
    modifiers: Option<&ResolvedWindowFunctionModifiers>,
) -> Option<(String, String)> {
    let modifiers = modifiers?;
    if modifiers.null_treatment == Some(WindowNullTreatment::IgnoreNulls) {
        return problem("PIE-B1003", "window_ignore_nulls_not_admitted");
    }
    if modifiers.nth_direction == Some(WindowNthDirection::FromLast) {
        return problem("PIE-B1003", "window_from_last_not_admitted");
    }
    None
}

fn problem(code: &str, detail: &str) -> Option<(String, String)> {
    Some((code.to_owned(), detail.to_owned()))
}

/// py: `_project/project_sql_emission_windows.py:466`: R15: the exact target boundary for one
/// realized frame unit and exclusion.
pub fn frame_problem(frame: Option<&WindowFrameSpec>, target: &str) -> Option<(String, String)> {
    let frame = frame?;
    let unit = frame.unit.as_str();
    let Some((_, targets)) = FRAME_UNIT_TARGETS.iter().find(|(u, _)| *u == unit) else {
        return problem("PIE-B1003", "window_frame_unit_not_admitted");
    };
    let offset = [&frame.start, &frame.end]
        .iter()
        .any(|bound| OFFSET_BOUNDS.iter().any(|(kind, _)| *kind == bound.0));
    if !targets.contains(&target)
        || target == "mysql" && unit == "groups" && (offset || !rows::extended_expressions(target))
    {
        return problem("PIE-B1003", &format!("window_frame_{unit}_not_admitted"));
    }
    // MySQL computes `key - ?` in the type of the bound value, and its driver sends a count as
    // UNSIGNED: a bound below 0 is an error there.
    if (target, unit) == ("mysql", "range") && frame.parameters.iter().any(Option::is_some) {
        return problem("PIE-B1003", "window_frame_parameter_not_admitted");
    }
    match frame.exclusion {
        None | Some(WindowFrameExclusion::NoOthers) => None,
        Some(exclusion) if !EXCLUSION_TARGETS(exclusion).contains(&target) => {
            problem("PIE-B1003", "window_frame_exclusion_not_admitted")
        }
        Some(_) => None,
    }
}

/// native: R15: a value function over a ROWS frame with EXCLUDE TIES that PostgreSQL misreads.
pub fn excluded_ties_problem(
    target: &str,
    function: &str,
    arguments: &[Arc<WindowArgument>],
    frame: Option<&WindowFrameSpec>,
) -> Option<(String, String)> {
    let frame = frame.filter(|frame| {
        target == "postgres"
            && frame.unit == "rows"
            && frame.exclusion == Some(WindowFrameExclusion::Ties)
    })?;
    // A header parameter's offset may be 0, 1 or the largest: a misread at one of them is one.
    let distances = |(kind, text): &(String, String), read: &Option<_>| {
        let offsets = match read {
            Some(_) => vec![0, 1, i128::from(I64_MAX)],
            None => vec![literal_int(text.split(' ').next().unwrap_or_default())],
        };
        match kind.as_str() {
            "offset_preceding" => offsets.into_iter().map(|offset| Some(-offset)).collect(),
            "current_row" => vec![Some(0)],
            "offset_following" => offsets.into_iter().map(Some).collect(),
            _ => vec![None],
        }
    };
    let position = (arguments.iter().find(|item| item.role == "position"))
        .and_then(|item| item.literal.as_deref())
        .map_or(1, literal_int);
    let ends = distances(&frame.end, &frame.parameters[1]);
    if !(distances(&frame.start, &frame.parameters[0]).iter()).any(|start| {
        (ends.iter()).any(|end| postgres_misreads_ties(function, position, *start, *end))
    }) {
        return None;
    }
    problem(
        "PIE-B1003",
        &format!("window_{function}_exclude_ties_not_admitted"),
    )
}

/// py: `_project/project_sql_emission_windows.py:484`: R15: an offset RANGE frame needs its
/// exact single-key arithmetic premise (one signed Int ORDER key, never None on MySQL, whose
/// frame admits no second key that would place None).
pub fn offset_range_problem(
    frame: Option<&WindowFrameSpec>,
    orders: &[Arc<WindowOrderItem>],
    target: &str,
) -> Option<(String, String)> {
    let frame = frame.filter(|frame| frame.unit == "range")?;
    let offset = |kind: &str| OFFSET_BOUNDS.iter().any(|(k, _)| *k == kind);
    if !offset(&frame.start.0) && !offset(&frame.end.0) {
        return None;
    }
    let [order] = orders else {
        return problem("PIE-B1003", "range_frame_key_count_mismatch");
    };
    let realization = order.read.realization();
    if realization.tag != "Int" {
        return problem("PIE-B1003", "range_frame_key_type_not_admitted");
    }
    if target == "mysql" && !matches!(realization.nullable, BoolOrStr::Bool(false)) {
        return problem("PIE-B1003", "range_frame_nullable_key_not_admitted");
    }
    None
}

/// py: `_project/project_sql_emission_windows.py:506`: R15-INT-OFFSET-V1: each finite RANGE
/// threshold stays an exact signed64 value over the key's whole retained domain.
pub fn range_arithmetic_problem(
    frame: Option<&WindowFrameSpec>,
    offsets: &[(String, i128)],
    orders: &[Arc<WindowOrderItem>],
) -> Option<(String, String)> {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(
            Option<&WindowFrameSpec>,
            &[(String, i128)],
            &[Arc<WindowOrderItem>],
        ) -> Option<(String, String)>,
    >("windowing.range_arithmetic_problem")
    {
        return replaced(frame, offsets, orders);
    }
    if frame.is_none_or(|frame| frame.unit != "range") || offsets.is_empty() {
        return None;
    }
    let key = &orders[0];
    let realization = key.read.realization();
    let storage = rows::signed_range(&realization.storage);
    let proof = rows::proven_int_bounds(realization);
    let (Some(storage), Some((low, high))) = (storage, proof) else {
        return problem("PIE-B1004", "window_range_arithmetic_proof_missing");
    };
    if low < storage.0 || high > storage.1 {
        return problem("PIE-B1002", "window_range_key_out_of_range");
    }
    for (kind, offset) in offsets {
        // ASC PRECEDING and DESC FOLLOWING look below the key; the other two above.
        let sign: i128 = if (kind == "offset_preceding") == (key.direction == "asc") {
            -1
        } else {
            1
        };
        if i128::from(low) + sign * offset < i128::from(I64_MIN)
            || i128::from(high) + sign * offset > i128::from(I64_MAX)
        {
            return problem("PIE-B1002", "window_range_boundary_out_of_range");
        }
    }
    None
}

/// py: `_project/project_sql_emission_windows.py:533`: whether two realized specifications are
/// one complete OVER clause (reads by identity, directions, NULL posture and frames by value).
pub fn same_specification(left: &WindowSpecification, right: &WindowSpecification) -> bool {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&WindowSpecification, &WindowSpecification) -> bool,
    >("windowing.same_specification")
    {
        return replaced(left, right);
    }
    left.partitions.len() == right.partitions.len()
        && left
            .partitions
            .iter()
            .zip(&right.partitions)
            .all(|(a, b)| Arc::ptr_eq(&a.1, &b.1))
        && left.orders.len() == right.orders.len()
        && left.orders.iter().zip(&right.orders).all(|(a, b)| {
            Arc::ptr_eq(&a.read, &b.read) && a.direction == b.direction && a.nulls == b.nulls
        })
        && _frame_identity(left.frame.as_deref()) == _frame_identity(right.frame.as_deref())
}

/// py: `_project/project_sql_emission_windows.py:554`
pub fn _frame_identity(
    frame: Option<&WindowFrameSpec>,
) -> Option<(
    &str,
    &(String, String),
    &(String, String),
    Option<WindowFrameExclusion>,
)> {
    frame.map(|frame| {
        (
            frame.unit.as_str(),
            &frame.start,
            &frame.end,
            frame.exclusion,
        )
    })
}

/// py: `_project/project_sql_emission_windows.py:568`
/// The published rule one retained window demand belongs to (`entry.family.value`,
/// `entry.subject.kind.value`).
pub fn demand_rule(family: &str, subject_kind: &str) -> Option<&'static str> {
    if family != "window" {
        return None;
    }
    Some(
        DEMAND_RULES
            .iter()
            .find(|(kind, _)| *kind == subject_kind)
            .map_or("R14", |(_, rule)| *rule),
    )
}

/// py: `_project/project_sql_emission_windows.py:576`: the node contribution of one window
/// column (the builder and the verifier both call this).
pub fn column_nodes(column: &WindowColumn) -> i64 {
    let specification = &column.specification;
    let count = 1
        + column.arguments.len()
        + specification.partitions.len()
        + specification.orders.len()
        + usize::from(specification.frame.is_some())
        + usize::from(column.guard.is_some());
    i64::try_from(count).expect("a node count fits i64")
}

/// py: `_project/project_sql_emission_windows.py:594`: the bounded node contribution of one
/// realized window stage (`value_nodes` is unread).
pub fn node_count(stage: &WindowStage) -> i64 {
    i64::try_from(stage.definitions.len()).expect("a definition count fits i64")
        + stage.columns.iter().map(|c| column_nodes(c)).sum::<i64>()
}

/// py: `_project/project_sql_emission_windows.py:600`: every window occurrence, grouped by
/// the block whose stage computes it.
pub fn windowed_blocks(plan: &ProjectSQLPlan) -> IndexMap<Arc<Ref>, Vec<Arc<ProjectSQLWindow>>> {
    let mut owners: IndexMap<Arc<Ref>, Vec<Arc<ProjectSQLWindow>>> = IndexMap::new();
    for window in &plan.windows {
        owners
            .entry(window.block.clone())
            .or_default()
            .push(window.clone());
    }
    owners
}

/// py: `_project/project_sql_emission_windows.py:609`: each window's single retained policy,
/// keyed by the window ref (empty when one window has two).
pub fn window_policies(plan: &ProjectSQLPlan) -> IndexMap<Arc<Ref>, Arc<ProjectSQLWindowPolicy>> {
    let mut result = IndexMap::new();
    for policy in &plan.window_policies {
        if result.contains_key(&policy.window) {
            return IndexMap::new();
        }
        result.insert(policy.window.clone(), policy.clone());
    }
    result
}

/// py: `_project/project_sql_emission_windows.py:620`: each window's arguments by position,
/// keyed by the window ref.
pub fn window_arguments(
    plan: &ProjectSQLPlan,
) -> IndexMap<Arc<Ref>, Vec<Arc<plan_windows::ProjectSQLWindowArgument>>> {
    let mut result: IndexMap<Arc<Ref>, Vec<Arc<plan_windows::ProjectSQLWindowArgument>>> =
        IndexMap::new();
    for argument in &plan.window_arguments {
        result
            .entry(argument.window.clone())
            .or_default()
            .push(argument.clone());
    }
    for items in result.values_mut() {
        items.sort_by_key(|item| item.position);
    }
    result
}

/// py: `_project/project_sql_emission_windows.py:631`: each window's input uses by position,
/// keyed by the window ref.
pub fn window_uses(
    plan: &ProjectSQLPlan,
) -> IndexMap<Arc<Ref>, Vec<Arc<plan_windows::ProjectSQLWindowUse>>> {
    let mut result: IndexMap<Arc<Ref>, Vec<Arc<plan_windows::ProjectSQLWindowUse>>> =
        IndexMap::new();
    for item in &plan.window_uses {
        result
            .entry(item.window.clone())
            .or_default()
            .push(item.clone());
    }
    for items in result.values_mut() {
        items.sort_by_key(|item| item.position);
    }
    result
}

/// py: `_project/project_sql_emission_windows.py:642`: one exact structural integer literal
/// (`str(value)` of an int that is not a bool), or None.
pub fn _integer_literal(value: Option<&PyValue>) -> Option<String> {
    match value {
        Some(PyValue::Int(value)) => Some(value.decimal_unlimited()),
        _ => None,
    }
}

/// py: `_project/project_sql_emission_windows.py:648`: one static Text default, escaped by the
/// literal owner (a str without NUL, on PostgreSQL or MySQL).
pub fn _text_literal(value: Option<&PyValue>, family: Option<&str>) -> Option<String> {
    let family = family.filter(|family| matches!(*family, "postgres" | "mysql"))?;
    match value {
        // A str holding a lone surrogate cannot encode: Python's caught UnicodeError.
        Some(text @ PyValue::Str(s)) if s.as_str().is_some_and(|t| !t.contains('\0')) => {
            Some(parameters::scalar_token("Text", text, family))
        }
        _ => None,
    }
}

/// The text of a default that `parameters::plain_text` lets stand between quotes.
fn plain_default(token: &str) -> Option<&str> {
    let quoted = token.strip_prefix("_binary").unwrap_or(token);
    (quoted.strip_prefix('\'')?.strip_suffix('\'')).filter(|text| parameters::plain_text(text))
}

/// py: `_project/project_sql_emission_windows.py:660`
pub fn text_default_width(default: Option<&str>, family: &str) -> Option<i64> {
    let default = default.filter(|d| *d != "NULL")?;
    let count = |octets: &[u8]| {
        std::str::from_utf8(octets)
            .ok()
            .map(|text| text.chars().count() as i64)
    };
    if let Some(text) = plain_default(default) {
        return count(text.as_bytes());
    }
    if family == "mysql" {
        let hex = default.strip_prefix("X'")?.strip_suffix('\'')?;
        if hex.len() % 2 != 0
            || !hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return None;
        }
        let octets: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex digits"))
            .collect();
        return if octets.contains(&0) {
            None
        } else {
            count(&octets)
        };
    }
    if !(default.starts_with("E'") && default.ends_with('\'')) {
        return None;
    }
    let chars: Vec<char> = default.chars().collect();
    // `default[2:-1]`: empty for the two-character `E'`.
    let mut encoded = &chars[2..(chars.len() - 1).max(2)];
    let mut octets = Vec::new();
    while !encoded.is_empty() {
        if encoded.len() < 4
            || encoded[0] != '\\'
            || encoded[1..4].iter().any(|c| !('0'..='7').contains(c))
        {
            return None;
        }
        let octet = encoded[1..4]
            .iter()
            .fold(0u32, |n, c| n * 8 + (*c as u32 - '0' as u32));
        if octet == 0 || octet > 255 {
            return None;
        }
        octets.push(octet as u8);
        encoded = &encoded[4..];
    }
    count(&octets)
}

/// A builder's `(code, detail)` refusal.
pub type Refusal = (String, String);

fn refuse<T>(code: &str, detail: &str) -> Result<T, Refusal> {
    Err((code.to_owned(), detail.to_owned()))
}

/// `policy.navigation.offset_fact`.
fn offset_fact(navigation: &plan_windows::Navigation) -> &Arc<NavigationOffsetFact> {
    match navigation {
        plan_windows::Navigation::NavigationWindowSemanticFact(n) => &n.offset_fact,
        plan_windows::Navigation::NavigationWindowComputation(n) => &n.offset_fact,
    }
}

/// `policy.frame_value.position_fact`.
fn position_fact(frame_value: &plan_windows::FrameValue) -> Option<&Arc<NthValuePositionFact>> {
    match frame_value {
        plan_windows::FrameValue::FrameValueWindowSemanticFact(f) => f.position_fact.as_ref(),
        plan_windows::FrameValue::FrameValueWindowComputation(f) => f.position_fact.as_ref(),
    }
}

/// The node identity of a count fact's expression (`is` compares AST nodes).
fn fact_node(expression: &LiteralExprOrParameterRefExpr) -> NodeId {
    match expression {
        LiteralExprOrParameterRefExpr::LiteralExpr(id) => id.raw(),
        LiteralExprOrParameterRefExpr::ParameterRefExpr(id) => id.raw(),
    }
}

/// `int(literal)` of an exact integer literal's text; beyond i128 it saturates (every caller
/// only compares it with a signed64 bound or zero).
fn literal_int(literal: &str) -> i128 {
    literal.parse().unwrap_or(if literal.starts_with('-') {
        i128::MIN
    } else {
        i128::MAX
    })
}

/// py: `_project/project_sql_emission_windows.py:696`: one header-parameter window argument as
/// its native placeholder leaf.
pub fn parameter_argument(
    family: Option<&str>,
    policy: &ProjectSQLWindowPolicy,
    item: &Arc<ProjectSQLWindowArgument>,
    native: Option<&mut Uses>,
) -> Result<Arc<rows::SQLParameterRead>, Refusal> {
    let role = item.role.value();
    let r#use = native
        .and_then(|native| parameters::take_use(native, &OriginalRef::Project(item.r#ref.clone())));
    let family = family.filter(|f| STRUCTURAL_COUNT_STORAGE.iter().any(|(k, _)| k == f));
    let (Some(family), Some(parameter), Some(r#use)) = (family, item.parameter.as_ref(), r#use)
    else {
        return refuse("PIE-B1008", "internal_native_occurrence_allocation");
    };
    if !matches!(&r#use.parameter, Some(Parameter::Project(p)) if Arc::ptr_eq(p, parameter)) {
        return refuse("PIE-B1008", "internal_native_occurrence_allocation");
    }
    let tag = parameter.tag.as_str();
    let nullable = parameter.value_type.nullability == EffectiveNullability::Nullable;
    let realization = if COUNT_ROLES.contains(&role) {
        let fact = match (role, &policy.navigation, &policy.frame_value) {
            ("offset", Some(navigation), _) => {
                offset_fact(navigation).expression.as_ref().map(fact_node)
            }
            ("position", _, Some(frame_value)) => Some(fact_node(
                &position_fact(frame_value)
                    .expect("AttributeError: 'NoneType' object has no attribute 'expression'")
                    .expression,
            )),
            ("bucket", _, _) if policy.bucket_count.is_none() => Some(item.expression.raw()),
            _ => None,
        };
        if fact != Some(item.expression.raw()) || tag != "Int" || nullable {
            return refuse("PIE-B1004", "window_count_parameter_missing");
        }
        count_realization(family, role, false, None).expect("the unbound interval always exists")
    } else if role == "default"
        && !(tag == "Int" || tag == "Text" && rows::extended_expressions(family))
    {
        // R2 on MySQL recovers no Text default of a parameter, which 0.1.11 refused.
        return refuse("PIE-B1003", "window_default_not_admitted");
    } else if role == "value" && !matches!(tag, "Int" | "Float") {
        return refuse("PIE-B1003", "window_parameter_not_admitted");
    } else if !matches!(role, "value" | "default") {
        return refuse("PIE-B1003", "window_argument_not_admitted");
    } else {
        rows::parameter_realization(family, tag, nullable, false, &PyValue::None, None)
            .unwrap_or_else(|raised| panic!("{}: {}", raised.class, raised.message))
    };
    Ok(Arc::new(rows::SQLParameterRead {
        original: Original::WindowArgument(item.clone()),
        physical_type: r#use.physical_type.clone(),
        r#use,
        realization,
    }))
}

/// A LIMIT or a frame offset that a header parameter gives, as its native placeholder leaf.
pub fn count_parameter(
    family: &str,
    read: &Arc<ProjectSQLCountRead>,
    native: Option<&mut Uses>,
) -> Result<Arc<rows::SQLParameterRead>, Refusal> {
    let r#use = native
        .and_then(|native| parameters::take_use(native, &OriginalRef::Project(read.r#ref.clone())))
        .filter(|found| {
            matches!(&found.parameter, Some(Parameter::Project(p)) if Arc::ptr_eq(p, &read.parameter))
        });
    let Some(r#use) = r#use.filter(|_| count_storage(family, SIGNED64).is_some()) else {
        return refuse("PIE-B1008", "internal_native_occurrence_allocation");
    };
    Ok(Arc::new(rows::SQLParameterRead {
        original: Original::Count(read.clone()),
        physical_type: r#use.physical_type.clone(),
        r#use,
        realization: count_realization(family, SIGNED64, false, None)
            .expect("the unbound interval always exists"),
    }))
}

/// py: `_project/project_sql_emission_windows.py:736`: realize this occurrence's arguments from
/// their retained authority (a value is an established pre-window port; an offset, default,
/// bucket or position is an exact literal; a header-parameter read is a native placeholder
/// taken from `native`).
pub fn independent_arguments(
    ast: &Ast,
    policy: &ProjectSQLWindowPolicy,
    items: &[Arc<ProjectSQLWindowArgument>],
    uses: &[Arc<ProjectSQLWindowUse>],
    available: &rows::StageColumns,
    family: Option<&str>,
    mut native: Option<&mut Uses>,
) -> Result<Vec<Arc<WindowArgument>>, Refusal> {
    let mut ports = std::collections::HashMap::new();
    for r#use in uses {
        if r#use.role == WindowDependencyRole::WindowArgument {
            ports.insert(r#use.role_position, r#use);
        }
    }
    let navigation = policy.navigation.as_ref();
    let mut realized = Vec::new();
    let argument = |position, role: &str| WindowArgument {
        position,
        role: role.to_owned(),
        read: None,
        literal: None,
        parameter: None,
    };
    for item in items {
        let role = item.role.value();
        if matches!(item.expression, Expr::ParameterRefExpr(_)) {
            let leaf = parameter_argument(family, policy, item, native.as_deref_mut())?;
            realized.push(Arc::new(WindowArgument {
                parameter: Some(leaf),
                ..argument(item.position, role)
            }));
            continue;
        }
        let literal = match role {
            "value" if matches!(item.expression, Expr::LiteralExpr(_)) => {
                return refuse("PIE-B1003", "window_value_not_admitted");
            }
            "value" => {
                let read = ports.get(&0).and_then(|r#use| {
                    r#use
                        .input
                        .as_ref()
                        .and_then(|input| available.get(&rows::PlanRef::Project(input.clone())))
                });
                let Some(read) = read else {
                    return refuse(
                        "PIE-B1001",
                        "internal_window_value_outside_pre_window_input",
                    );
                };
                realized.push(Arc::new(WindowArgument {
                    read: Some(read.clone()),
                    ..argument(item.position, role)
                }));
                continue;
            }
            "offset" => {
                let fact = navigation.map(offset_fact);
                match fact.and_then(|f| f.effective_value.as_ref()) {
                    Some(value)
                        if fact.is_some_and(|f| f.expression.is_some())
                            && *value >= PyInt::from(0) =>
                    {
                        value.decimal_unlimited()
                    }
                    _ => return refuse("PIE-B1004", "window_offset_static_value_missing"),
                }
            }
            "default" => {
                let fact = navigation.map(|n| n.default_fact());
                let Some(fact) = fact.filter(|f| f.expression.is_some()) else {
                    return refuse("PIE-B1004", "window_default_static_value_missing");
                };
                if fact.always_null {
                    "NULL".to_owned()
                } else {
                    let raw: Option<PyValue> = match fact.expression {
                        Some(
                            NameExprOrDottedNameExprOrLiteralExprOrParameterRefExpr::LiteralExpr(
                                id,
                            ),
                        ) => {
                            let tag = fact
                                .value_type
                                .as_ref()
                                .map_or("", |known| known.resolved_type.name.as_str());
                            Some((&ast.get(id).value.typed(tag)).into())
                        }
                        _ => None,
                    };
                    let literal = _integer_literal(raw.as_ref()).or_else(|| {
                        _text_literal(
                            raw.as_ref(),
                            family.filter(|f| rows::extended_expressions(f)),
                        )
                    });
                    let Some(literal) = literal else {
                        return refuse("PIE-B1003", "window_default_not_admitted");
                    };
                    literal
                }
            }
            "bucket" => match &policy.bucket_count {
                Some(count) if *count > PyInt::from(0) => count.decimal_unlimited(),
                _ => return refuse("PIE-B1004", "window_bucket_static_value_missing"),
            },
            "position" => {
                let fact = policy.frame_value.as_ref().and_then(position_fact);
                match fact.and_then(|f| f.effective_value.as_ref()) {
                    Some(value) if *value > PyInt::from(0) => value.decimal_unlimited(),
                    _ => return refuse("PIE-B1004", "window_position_static_value_missing"),
                }
            }
            _ => return refuse("PIE-B1003", "window_argument_not_admitted"),
        };
        realized.push(Arc::new(WindowArgument {
            literal: Some(literal),
            ..argument(item.position, role)
        }));
    }
    Ok(realized)
}

/// The partition and ORDER reads one occurrence's policy names (Python's `reads` dict).
pub struct SpecificationReads {
    pub partition: Vec<(
        Arc<WindowPartitionFieldBinding>,
        Option<Arc<rows::StageColumn>>,
    )>,
    pub order: Vec<(Arc<WindowOrderFieldBinding>, Option<Arc<rows::StageColumn>>)>,
}

/// py: `_project/project_sql_emission_windows.py:811`: one realized OVER specification from
/// its exact retained policy.
pub fn _specification(
    ast: &Ast,
    policy: &ProjectSQLWindowPolicy,
    reads: &SpecificationReads,
    target: &str,
    native: Option<&mut Uses>,
) -> Result<WindowSpecification, Refusal> {
    let mut partitions = Vec::new();
    for (binding, read) in &reads.partition {
        let Some(read) = read else {
            return refuse(
                "PIE-B1001",
                "internal_window_partition_outside_pre_window_input",
            );
        };
        if !partition_key_admitted(read.realization(), target) {
            return refuse("PIE-B1002", "window_partition_key_not_admitted");
        }
        partitions.push((binding.clone().into(), read.clone()));
    }
    let mut orders = Vec::new();
    for (position, (binding, read)) in reads.order.iter().enumerate() {
        let Some(read) = read else {
            return refuse(
                "PIE-B1001",
                "internal_window_order_outside_pre_window_input",
            );
        };
        if !order_key_admitted(read.realization(), target) {
            return refuse("PIE-B1002", "window_order_key_not_admitted");
        }
        let direction = binding.effective_direction.as_str();
        if !matches!(direction, "asc" | "desc") {
            return refuse("PIE-B1004", "window_order_direction_missing");
        }
        orders.push(Arc::new(WindowOrderItem {
            position: i64::try_from(position).expect("an ORDER position fits i64"),
            read: read.clone(),
            direction: direction.to_owned(),
            nulls: ast.get(binding.order_item).null_order(),
            binding: binding.clone().into(),
        }));
    }
    let (frame, offsets) = _frame(ast, policy, target, native)?;
    if let Some(problem) = offset_range_problem(frame.as_deref(), &orders, target)
        .or_else(|| range_arithmetic_problem(frame.as_deref(), &offsets, &orders))
    {
        return Err(problem);
    }
    Ok(WindowSpecification {
        partitions,
        orders,
        frame,
        symbol: None,
        parent: None,
    })
}

/// The side of a `FrameGuard` of a planned window, and the read of the header parameter that it
/// tests.
pub fn planned_guard<'a>(
    ast: &Ast,
    family: &str,
    function: &str,
    policy: &'a ProjectSQLWindowPolicy,
) -> Option<(FrameSide, Option<&'a Arc<ProjectSQLCountRead>>)> {
    use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as V;
    let V::ValidatedFrame(frame) = &policy.specification.frame else {
        return None;
    };
    let mut reads = policy.frame_parameters.iter();
    let mut bound = |bound: &WindowFrameBound| {
        let (offset, read) = match bound.offset {
            Some(Expr::ParameterRefExpr(_)) => (None, reads.next()),
            Some(Expr::LiteralExpr(id)) => {
                (_integer_literal(Some(&(&ast.get(id).value).into())), None)
            }
            _ => (None, None),
        };
        (distance(bound.kind.value(), offset.as_deref()), read)
    };
    let (start, first) = bound(ast.get(frame.resolved.start?));
    let (end, last) = bound(ast.get(frame.resolved.end?));
    let side = guarded_side(family, function, start, end)?;
    Some((
        side,
        if side == FrameSide::Before {
            last
        } else {
            first
        },
    ))
}

/// The side of the `FrameGuard` that a window column needs, and the offset read that it repeats.
pub fn required_guard<'a>(
    family: &str,
    column: &'a WindowColumn,
) -> Option<(FrameSide, Option<&'a Arc<rows::SQLParameterRead>>)> {
    let frame = column.specification.frame.as_deref()?;
    let side = guarded_side(
        family,
        &column.function,
        bound(&frame.start),
        bound(&frame.end),
    )?;
    Some((
        side,
        frame.parameters[usize::from(side == FrameSide::Before)].as_ref(),
    ))
}

/// Whether a column has the guard that it needs; the checks of its leaf are the caller's.
pub fn guard_agrees(family: &str, column: &WindowColumn) -> bool {
    match (&column.guard, required_guard(family, column)) {
        (None, None) => true,
        (Some(guard), Some((side, offset))) => {
            guard.side == side && guard.parameter.is_some() == offset.is_some()
        }
        _ => false,
    }
}

/// `distance` of a frame's realized bound.
fn bound((kind, text): &(String, String)) -> Option<i128> {
    // A header parameter's bound has no number.
    let number = (text.split(' ').next()).filter(|text| text.parse::<i64>().is_ok());
    distance(kind, number)
}

/// The frame of a MIN or MAX on MySQL over `specification`.
pub fn extreme_frame(
    column: &WindowColumn,
    specification: &WindowSpecification,
) -> mysql_edges::Frame {
    use mysql_edges::Bound::{At, Given, Unbounded};
    let frame = specification.frame.as_deref();
    let end = |at: &(String, String), given: bool| match bound(at) {
        _ if given => Given,
        distance => distance.map_or(Unbounded, At),
    };
    mysql_edges::Frame {
        rows: !specification.orders.is_empty() && frame.is_some_and(|frame| frame.unit == "rows"),
        ends: frame.map_or([Unbounded, At(0)], |frame| {
            let [start, given] = &frame.parameters;
            [
                end(&frame.start, start.is_some()),
                end(&frame.end, given.is_some()),
            ]
        }),
        empty: column.guard.is_some(),
    }
}

/// What a MIN or MAX over a window reads.
pub fn extreme_read(column: &WindowColumn) -> Option<&Arc<rows::StageColumn>> {
    match column.arguments.as_slice() {
        [argument] if matches!(&*column.function, "min" | "max") => argument.read.as_ref(),
        _ => None,
    }
}

/// The window that a MIN or MAX of `read` on MySQL has in place of its own (`mysql_edges::running`),
/// and whether rows that tie on its keys and that the frame holds can have other values.
pub fn running_window(
    column: &WindowColumn,
    read: &rows::StageColumn,
) -> Option<(WindowSpecification, bool)> {
    let specification = &column.specification;
    if specification.orders.is_empty() {
        return None;
    }
    let frame = extreme_frame(column, specification);
    let mysql_edges::Running { reversed, peers } = mysql_edges::running(frame.rows, frame.ends)?;
    let turned = |key: &Arc<WindowOrderItem>| {
        let descending = (key.direction == "desc") != reversed;
        let first_none = key.nulls.is_first() != reversed;
        order_item(key, (key.position, &key.read), descending, first_none)
    };
    let orders: Vec<_> = specification.orders.iter().map(turned).collect();
    let other = orders.iter().all(|key| key.read.name != read.name);
    let bound = |kind: &str, text: &str| (kind.to_owned(), text.to_owned());
    let window = WindowSpecification {
        partitions: specification.partitions.clone(),
        orders,
        frame: Some(Arc::new(WindowFrameSpec {
            unit: "rows".to_owned(),
            start: bound("unbounded_preceding", "UNBOUNDED PRECEDING"),
            end: bound("current_row", "CURRENT ROW"),
            exclusion: None,
            parameters: [None, None],
        })),
        symbol: None,
        parent: None,
    };
    Some((window, peers && other))
}

/// `window` with the value `read` of a MIN or MAX as its last key.
pub fn sorted_ties(
    mut window: WindowSpecification,
    column: &WindowColumn,
    read: &Arc<rows::StageColumn>,
) -> WindowSpecification {
    let last = window.orders.last().map(|key| {
        let maximum = column.function == "max";
        order_item(key, (key.position + 1, read), maximum, false)
    });
    window.orders.extend(last);
    window
}

/// `grouping::or_zero` of the aggregate `function` over the frames of `window`.
fn or_zero(
    function: &str,
    arguments: &[Arc<WindowArgument>],
    window: &WindowSpecification,
) -> bool {
    let value = (arguments.first())
        .and_then(|argument| argument.read.as_ref())
        .map(|read| &**read.realization());
    let has_row = (window.frame.as_ref()).is_some_and(|frame| {
        frame_holds_its_row(bound(&frame.start), bound(&frame.end), frame.exclusion)
    });
    grouping::or_zero(function, value, has_row)
}

/// A key of `read` at a position of the window of `key`.
fn order_item(
    key: &WindowOrderItem,
    (position, read): (i64, &Arc<rows::StageColumn>),
    descending: bool,
    first_none: bool,
) -> Arc<WindowOrderItem> {
    Arc::new(WindowOrderItem {
        position,
        read: Arc::clone(read),
        direction: if descending { "desc" } else { "asc" }.to_owned(),
        nulls: if first_none {
            NullOrder::First
        } else {
            NullOrder::Last
        },
        binding: key.binding.clone(),
    })
}

/// A frame bound's distance from the current row, None where it is unbounded; 1 stands for the
/// offset of a header parameter, which has no text.
fn distance(kind: &str, offset: Option<&str>) -> Option<i128> {
    let offset = offset.map_or(1, literal_int);
    match kind {
        "offset_preceding" => Some(-offset),
        "current_row" => Some(0),
        "offset_following" => Some(offset),
        _ => None,
    }
}

/// `frame_side` where MySQL would take the current row all the same.
// server fault: frame-of-one-constant-row
fn guarded_side(
    family: &str,
    function: &str,
    start: Option<i128>,
    end: Option<i128>,
) -> Option<FrameSide> {
    let framed = AGGREGATE.contains(&function) || FRAME_VALUE.contains(&function);
    (family == "mysql" && framed)
        .then(|| frame_side(start, end))
        .flatten()
}

/// py: `_project/project_sql_emission_windows.py:845`: one realized frame and its finite
/// offsets (exact non-negative counts or distances inside signed64), or None without a frame.
pub fn _frame(
    ast: &Ast,
    policy: &ProjectSQLWindowPolicy,
    target: &str,
    mut native: Option<&mut Uses>,
) -> Result<(Option<Arc<WindowFrameSpec>>, Vec<(String, i128)>), Refusal> {
    use pietto_semantic::py::ValidatedFrameOrValidatedFrameNotApplicable as V;
    let resolved = match &policy.specification.frame {
        V::ValidatedFrame(frame) => &frame.resolved,
        V::ValidatedFrameNotApplicable(frame) => &frame.resolved,
    };
    let Some(unit) = resolved.unit else {
        return Ok((None, Vec::new()));
    };
    let (Some(start), Some(end)) = (resolved.start, resolved.end) else {
        return refuse("PIE-B1004", "window_frame_bound_missing");
    };
    let mut bounds = Vec::new();
    let mut offsets = Vec::new();
    let mut placeholders = [None, None];
    let mut reads = policy.frame_parameters.iter();
    for (position, bound) in [start, end].into_iter().enumerate() {
        let bound = ast.get(bound);
        let kind = bound.kind.value();
        if let Some((_, spelling)) = BOUND_SPELLING.iter().find(|(k, _)| *k == kind) {
            bounds.push((kind.to_owned(), (*spelling).to_owned()));
            continue;
        }
        let suffix = OFFSET_BOUNDS
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, s)| *s);
        if let (Some(suffix), Some(Expr::ParameterRefExpr(_))) = (suffix, bound.offset) {
            let Some(read) = reads.next() else {
                return refuse("PIE-B1004", "window_frame_offset_missing");
            };
            // A binding checks the arithmetic of a RANGE offset; here 1 stands for any but 0.
            offsets.push((kind.to_owned(), 1));
            bounds.push((kind.to_owned(), suffix.to_owned()));
            placeholders[position] = Some(count_parameter(target, read, native.as_deref_mut())?);
            continue;
        }
        // `getattr(bound.offset, "value", None)`: only a literal offset has a value.
        let value: Option<PyValue> = match bound.offset {
            Some(Expr::LiteralExpr(id)) => Some((&ast.get(id).value).into()),
            _ => None,
        };
        let literal = _integer_literal(value.as_ref());
        let (Some(suffix), Some(literal)) = (suffix, literal) else {
            return refuse("PIE-B1004", "window_frame_offset_missing");
        };
        let offset = literal_int(&literal);
        if offset < 0 {
            return refuse("PIE-B1004", "window_frame_offset_missing");
        }
        bounds.push((kind.to_owned(), format!("{literal} {suffix}")));
        offsets.push((kind.to_owned(), offset));
    }
    let [start, end]: [(String, String); 2] = bounds.try_into().expect("two bounds");
    let frame = WindowFrameSpec {
        unit: unit.value().to_owned(),
        start,
        end,
        exclusion: resolved.exclusion,
        parameters: placeholders,
    };
    let mut refused = frame_problem(Some(&frame), target);
    if refused.is_none()
        && offsets
            .iter()
            .any(|(_, offset)| *offset > i128::from(I64_MAX))
    {
        refused = problem("PIE-B1002", "window_frame_offset_out_of_range");
    }
    match refused {
        Some(refused) => Err(refused),
        None => Ok((Some(Arc::new(frame)), offsets)),
    }
}

/// py: `_project/project_sql_emission_windows.py:880`: realize one window stage; every
/// occurrence keeps its own result column (Python's `symbol` is always `SQLSymbol`, dropped;
/// `native` is the statement's parameter uses).
pub fn build_stage(
    ast: &Ast,
    request: &PreparedEmission,
    block: &ProjectSQLSelectBlock,
    exports: &[Arc<ProjectSQLStagePort>],
    available: &rows::StageColumns,
    occurrences: &[Arc<ProjectSQLWindow>],
    policies: &IndexMap<Arc<Ref>, Arc<ProjectSQLWindowPolicy>>,
    arguments: &IndexMap<Arc<Ref>, Vec<Arc<ProjectSQLWindowArgument>>>,
    uses: &IndexMap<Arc<Ref>, Vec<Arc<ProjectSQLWindowUse>>>,
    position_base: i64,
    mut native: Option<&mut Uses>,
) -> Result<(Vec<Arc<WindowColumn>>, Arc<WindowStage>), Arc<Blocker>> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_sql_emission_windows.build_stage",
    );
    let _frame = crate::frames::enter("build_stage");
    let target = request.family.as_str();
    let mut columns: Vec<Arc<WindowColumn>> = Vec::new();
    let mut definitions: Vec<Arc<WindowDefinition>> = Vec::new();
    // One generated definition per retained named declaration and complete realized
    // specification, in first-use order (see the Python comment).
    let mut declared: Vec<(Id<NamedWindowDeclaration>, Arc<WindowDefinition>)> = Vec::new();
    if occurrences.len() != exports.len() {
        return Err(blocker(
            "PIE-B1001",
            "internal_window_export_denominator",
            &block.r#ref,
            None,
        ));
    }
    let (no_uses, no_arguments) = (Vec::new(), Vec::new());
    for (offset, window) in occurrences.iter().enumerate() {
        let export = &exports[offset];
        if !Arc::ptr_eq(&export.source, &window.r#ref) {
            return Err(blocker(
                "PIE-B1001",
                "internal_window_result_port_drift",
                &window.r#ref,
                None,
            ));
        }
        let function = function_identity(ast, window).expect("a retained identity");
        let location = _window_site(ast, window);
        let fail =
            |(code, detail): Refusal| blocker(&code, &detail, &window.r#ref, location.clone());
        if !SPELLING.iter().any(|(k, _)| *k == function) {
            let (code, detail) = unsupported_function(Some(&function));
            return Err(fail((code.to_owned(), detail.to_owned())));
        }
        if AGGREGATE.contains(&function.as_str())
            && (!rows::extended_expressions(target) || !aggregate_target(target, &function))
        {
            return Err(fail(owned("PIE-B1003", "window_aggregate_not_admitted")));
        }
        let Some(policy) = policies.get(&window.r#ref) else {
            return Err(fail(owned("PIE-B1004", "window_policy_missing")));
        };
        if let Some(modifier) = unsupported_modifier(policy.modifiers.as_deref()) {
            return Err(fail(modifier));
        }
        let window_uses = uses.get(&window.r#ref).unwrap_or(&no_uses);
        let mut reads = SpecificationReads {
            partition: Vec::new(),
            order: Vec::new(),
        };
        let read_of = |r#use: &ProjectSQLWindowUse| {
            r#use
                .input
                .as_ref()
                .and_then(|input| available.get(&rows::PlanRef::Project(input.clone())))
                .cloned()
        };
        let at = |position: i64| usize::try_from(position).expect("IndexError: a role position");
        for r#use in window_uses {
            if r#use.role == WindowDependencyRole::WindowPartition {
                let binding = policy.partitions[at(r#use.role_position)].clone();
                reads.partition.push((binding, read_of(r#use)));
            } else if r#use.role == WindowDependencyRole::WindowOrder {
                let binding = policy.orders[at(r#use.role_position)].clone();
                reads.order.push((binding, read_of(r#use)));
            }
        }
        // The guard stands before the frame, and so does its placeholder.
        let guard = planned_guard(ast, target, &function, policy)
            .map(|(side, read)| {
                let read = read.map(|read| count_parameter(target, read, native.as_deref_mut()));
                Ok(FrameGuard {
                    side,
                    parameter: read.transpose()?,
                })
            })
            .transpose()
            .map_err(fail)?;
        let mut specification =
            _specification(ast, policy, &reads, target, native.as_deref_mut()).map_err(fail)?;
        // A placeholder is one occurrence's own, so a frame that holds one is written in place.
        if let Some(named) =
            (policy.named_use.as_ref()).filter(|_| policy.frame_parameters.is_empty())
        {
            let declaration = named.composed.base.target_declaration;
            let found = declared.iter().find(|(owner, item)| {
                *owner == declaration && same_specification(&item.specification, &specification)
            });
            let existing = match found {
                Some((_, item)) => item.clone(),
                None => {
                    let index = i64::try_from(definitions.len()).expect("fits i64");
                    let label = format!("w{index}");
                    let existing = Arc::new(WindowDefinition {
                        index,
                        symbol: SQLSymbol::new(index + 1, window.policy.clone(), label.clone()),
                        label,
                        specification: Arc::new(specification.clone()),
                        named_use: named.clone().into(),
                    });
                    definitions.push(existing.clone());
                    declared.push((declaration, existing.clone()));
                    existing
                }
            };
            specification.symbol = Some(existing.symbol.clone());
        }
        let items = arguments.get(&window.r#ref).unwrap_or(&no_arguments);
        let (_, arity) = ARITY.iter().find(|(k, _)| *k == function).expect("ARITY");
        let length = i64::try_from(items.len()).expect("fits i64");
        if !(arity[0] <= length && length <= arity[1]) || items.len() != window.arguments.len() {
            return Err(fail(owned("PIE-B1003", "window_signature_not_admitted")));
        }
        let realized = independent_arguments(
            ast,
            policy,
            items,
            window_uses,
            available,
            Some(target),
            native.as_deref_mut(),
        )
        .map_err(fail)?;
        // PostgreSQL's structural function parameters are int4. This is not the
        // value/default/result domain or R15's signed64 frame-offset law.
        let role = match function.as_str() {
            "ntile" => Some("bucket"),
            "nth_value" => Some("position"),
            "lag" | "lead" => Some("offset"),
            _ => None,
        };
        // A parameter count is checked per binding (STRUCTURAL_COUNT_INTERVAL).
        if target == "postgres"
            && let Some(role) = role
            && realized
                .iter()
                .any(|item| item.role == role && item.parameter.is_none())
        {
            let number = match role {
                "bucket" => policy.bucket_count.as_ref(),
                "position" => policy
                    .frame_value
                    .as_ref()
                    .and_then(position_fact)
                    .and_then(|f| f.effective_value.as_ref()),
                _ => policy
                    .navigation
                    .as_ref()
                    .and_then(|n| offset_fact(n).effective_value.as_ref()),
            }
            .expect("TypeError: an int structural count");
            if *number > PyInt::from(i32_max()) {
                return Err(fail(owned("PIE-B1002", "window_argument_out_of_range")));
            }
        }
        let position = position_base + i64::try_from(offset).expect("fits i64");
        let label = format!("c{position}");
        let Some(anchor) = result_anchor(&specification, &realized) else {
            return Err(fail(owned("PIE-B1004", "window_key_missing")));
        };
        let Some(retained) = result_value(window) else {
            return Err(fail(owned("PIE-B1004", "window_result_type_missing")));
        };
        if AGGREGATE.contains(&function.as_str())
            && let Some(problem) = aggregate_argument_problem(target, &function, &realized)
        {
            return Err(fail(problem));
        }
        if let Some(problem) =
            excluded_ties_problem(target, &function, &realized, specification.frame.as_deref())
        {
            return Err(fail(problem));
        }
        let (realization, problem) = result_realization(target, &function, &realized, &retained);
        let Some(realization) = realization else {
            return Err(fail(problem.expect("a refusal")));
        };
        let (argument_cast, result_cast) = aggregate_casts(target, &function, &realized);
        let selected = window.selected.is_some();
        let origin = Arc::new(WindowOrigin {
            kind: "window_result".to_owned(),
            window: window.clone().into(),
            result: export.r#ref.clone().into(),
            inputs: window.inputs.iter().cloned().map(Into::into).collect(),
            function: Some(function.clone()),
            selected,
            definition: None,
            policy: Some(policy.clone().into()),
        });
        columns.push(Arc::new(WindowColumn {
            or_zero: or_zero(&function, &realized, &specification),
            ordinal: position,
            export: export.clone().into(),
            window: window.clone().into(),
            function,
            arguments: realized,
            specification: Arc::new(specification),
            inputs: window.inputs.iter().cloned().map(Into::into).collect(),
            symbol: SQLSymbol::new(position + 1, export.r#ref.clone(), label.clone()),
            column: stage_column(
                &anchor,
                position,
                &label,
                export.r#ref.clone().into(),
                origin,
                realization,
            ),
            label,
            selected,
            argument_cast,
            result_cast,
            guard,
        }));
    }
    let stage = Arc::new(WindowStage {
        r#ref: block.r#ref.clone().into(),
        definitions,
        columns: columns.clone(),
    });
    Ok((columns, stage))
}

fn owned(code: &str, detail: &str) -> Refusal {
    (code.to_owned(), detail.to_owned())
}

/// py: `_project/project_sql_emission_windows.py:1109`: the read a result column is built from:
/// the first ORDER key, else the first PARTITION key or column argument.
pub fn result_anchor(
    specification: &WindowSpecification,
    arguments: &[Arc<WindowArgument>],
) -> Option<Arc<rows::StageColumn>> {
    if let Some(order) = specification.orders.first() {
        return Some(order.read.clone());
    }
    if let Some((_, read)) = specification.partitions.first() {
        return Some(read.clone());
    }
    arguments.iter().find_map(|item| item.read.clone())
}

/// py: `_project/project_sql_emission_windows.py:1120`: R13's argument law over the window's
/// one column argument (ARITY admits none only for count()).
pub fn aggregate_argument_problem(
    family: &str,
    function: &str,
    arguments: &[Arc<WindowArgument>],
) -> grouping::Problem {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&str, &str, &[Arc<WindowArgument>]) -> grouping::Problem,
    >("windowing.aggregate_argument_problem")
    {
        return replaced(family, function, arguments);
    }
    let first = arguments.first()?;
    argument_read_problem(
        family,
        function,
        first.read.as_ref().map(|read| read.realization.as_deref()),
    )
}

/// `aggregate_argument_problem` over its one argument: `read` is None when that argument is not
/// a read, `Some(None)` for a read without a scalar realization.
pub fn argument_read_problem(
    family: &str,
    function: &str,
    read: Option<Option<&Realization>>,
) -> grouping::Problem {
    let Some(realization) = read else {
        return problem("PIE-B1003", "aggregate_argument_not_admitted");
    };
    // A window consumes an established field. Reuse the grouped numeric
    // carrier laws, including PostgreSQL's checked SUM result cast.
    let tag = realization.map(|r| r.tag.as_str());
    if family == "mysql" && matches!(function, "sum" | "avg") && tag == Some("Int") {
        if realization.is_some_and(grouping::mysql_summed_int) {
            return None;
        }
        return problem(
            "PIE-B1004",
            if function == "sum" {
                "sum_range_proof_missing"
            } else {
                "avg_range_proof_missing"
            },
        );
    }
    if let Some(value) = realization.filter(|r| matches!(r.tag.as_str(), "Float" | "Decimal")) {
        let decimal = value.tag == "Decimal";
        let valid = matches!(family, "postgres" | "mysql")
            && !value.binding
            && if decimal {
                rows::_decimal_parameters(family, value)
                    .is_some_and(|(p, s)| rows::decimal_fits_target(family, p, s))
            } else {
                rows::float_carrier(value, Some(family), false)
            };
        if !valid && matches!(function, "sum" | "avg") {
            return problem(
                "PIE-B1004",
                if decimal {
                    "decimal_sum_limit_exceeded"
                } else {
                    "float_aggregate_range_proof_missing"
                },
            );
        }
        if !valid && matches!(function, "count" | "min" | "max") {
            return problem(
                "PIE-B1003",
                &format!("{function}_argument_type_not_admitted"),
            );
        }
    }
    // `0.1.11` refused this window on MySQL, so R2 still refuses it.
    if function == "count"
        && matches!(tag, Some("Text" | "Bool"))
        && !rows::extended_expressions(family)
    {
        return problem("PIE-B1003", "count_argument_type_not_admitted");
    }
    grouping::resolved_argument_problem(function, true, realization, family, false)
}

/// py: `_project/project_sql_emission_windows.py:1145`: an aggregate's argument and result
/// casts; a MySQL rank or bucket (BIGINT UNSIGNED) is cast to SIGNED.
pub fn aggregate_casts(
    family: &str,
    function: &str,
    arguments: &[Arc<WindowArgument>],
) -> (Option<String>, Option<String>) {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(&str, &str, &[Arc<WindowArgument>]) -> (Option<String>, Option<String>),
    >("windowing.aggregate_casts")
    {
        return replaced(family, function, arguments);
    }
    if family == "mysql" && (RANKING.contains(&function) || function == "ntile") {
        return (None, Some("SIGNED".to_owned()));
    }
    let Some(first) = arguments.first().filter(|_| AGGREGATE.contains(&function)) else {
        return (None, None);
    };
    let read = first
        .read
        .as_ref()
        .and_then(|read| read.realization.as_deref());
    (
        if matches!(function, "sum" | "avg") {
            grouping::argument_cast(family, function, read)
        } else {
            None
        },
        grouping::result_cast(family, function, read, None),
    )
}

/// py: `_project/project_sql_emission_windows.py:1164`: R13's evidence of an aggregate over a
/// window, as of a grouped one.
pub fn aggregate_evidence(
    family: &str,
    function: &str,
    arguments: &[Arc<WindowArgument>],
) -> Vec<String> {
    let Some(first) = arguments.first().filter(|_| AGGREGATE.contains(&function)) else {
        return Vec::new();
    };
    let read = first
        .read
        .as_ref()
        .expect("AttributeError: 'NoneType' object has no attribute 'realization'");
    grouping::aggregate_evidence(family, function, Some(read.realization()), None)
}

/// Whether a window column is a `grouping::float_total`.
pub fn totals_float(column: &WindowColumn) -> bool {
    matches!(column.function.as_str(), "sum" | "avg")
        && (column.arguments.first())
            .and_then(|argument| argument.read.as_ref())
            .is_some_and(|read| grouping::float_argument(read.realization.as_deref()))
}

/// `rows::exact_mean_recipe` of a window column that is the average of a Decimal or a `Duration`.
pub fn exact_mean(family: &str, column: &WindowColumn) -> Option<String> {
    let read = (column.arguments.first()).and_then(|argument| argument.read.as_ref())?;
    let value = read.realization.as_deref();
    rows::exact_mean_recipe(family, value.filter(|_| column.function == "avg")?, None)
}

/// Whether MySQL checks a window in the projection around its SELECT: the `sum` of an Int.
pub fn checked_outside(column: &WindowColumn) -> bool {
    column.function == "sum" && column.column.realization().tag == "Int"
}

/// `rows::mysql_sum_guard` of a window's total.
pub fn sum_guard(family: &str, column: &WindowColumn) -> Option<[String; 2]> {
    let read = column.arguments.first()?.read.as_ref()?.realization();
    (column.function == "sum")
        .then(|| rows::mysql_sum_guard(family, read))
        .flatten()
}

/// Whether the SQL of a MySQL window column has several calls over its window.
pub fn several_calls(column: &WindowColumn) -> bool {
    totals_float(column) || column.guard.is_some() || exact_mean("mysql", column).is_some()
}

/// Whether a window column is `function` over a ROWS frame that starts at the current row. Where
/// a FIRST_VALUE and a LAST_VALUE read one name over such a frame, MySQL 8.4.12 gives the frame's
/// last row as its first.
// server fault: first-value-beside-last-value
pub fn reads_edge(column: &WindowColumn, function: &str) -> bool {
    column.function == function && starts_at_current_row(column)
}

/// Whether a window column has a ROWS frame that starts at the current row.
pub fn starts_at_current_row(column: &WindowColumn) -> bool {
    let starts = |text: &str| matches!(text, "CURRENT ROW" | "0 PRECEDING" | "0 FOLLOWING");
    (column.specification.frame.as_ref())
        .is_some_and(|frame| frame.unit == "rows" && starts(&frame.start.1))
}

/// Whether a window column adds up DOUBLE values on MySQL, an average of Int among them, for
/// which its statement takes the hint of `MysqlNeeds::windows`.
pub fn adds_doubles(column: &WindowColumn) -> bool {
    matches!(column.function.as_str(), "sum" | "avg") && column.column.realization().tag == "Float"
}

/// Whether the frame of a window reads a header parameter.
pub fn reads_parameter(column: &WindowColumn) -> bool {
    let frame = column.specification.frame.as_ref();
    frame.is_some_and(|frame| frame.parameters.iter().any(Option::is_some))
}

/// Whether the SQL writes the parameters of a window's frame in the WINDOW clause, after the
/// SELECT list: those of `several_totals` and of a value under a `FrameGuard`, which can
/// have several calls, where each writing of a parameter would bind again.
pub fn frame_last(column: &WindowColumn) -> bool {
    let read = (column.arguments.first()).and_then(|argument| argument.read.as_ref());
    let total = read.is_some_and(|read| several_totals(&column.function, &read.realization().tag));
    reads_parameter(column) && (total || column.guard.is_some())
}

/// Whether the SQL of a window of this type can have several calls: a Float or Decimal total, and
/// the average of a `Duration`.
fn several_totals(function: &str, tag: &str) -> bool {
    match function {
        "avg" => matches!(tag, "Float" | "Decimal" | "Duration"),
        "sum" => matches!(tag, "Float" | "Decimal"),
        _ => false,
    }
}

/// Whether a window of the plan whose frame reads a header parameter is one of `frame_last`: one of
/// `several_totals`, or a value that is `guarded`.
pub fn planned_frame_last(
    function: &str,
    guarded: bool,
    arguments: &[Arc<ProjectSQLWindowArgument>],
) -> bool {
    guarded
        || (arguments.first())
            .and_then(|argument| argument.value_type.as_ref())
            .is_some_and(|value| {
                value.kind == ValueTypeKind::Known
                    && value.resolved_type.kind == TypeKind::Builtin
                    && several_totals(function, &value.resolved_type.name)
            })
}

/// py: `_project/project_sql_emission_windows.py:1173`
/// Whether every window block in this plan is inside the admitted domain.
pub fn blocks_admitted(ast: &Ast, plan: &ProjectSQLPlan, single_input_use: bool) -> bool {
    let _ = single_input_use;
    let projections: HashSet<&Arc<Ref>> =
        plan.window_projections.iter().map(|p| &p.window).collect();
    plan.windows.iter().all(|window| {
        function_identity(ast, window).is_some_and(|name| SPELLING.iter().any(|(k, _)| *k == name))
            && (window.selected.is_none() || projections.contains(&window.r#ref))
    })
}

/// py: `_project/project_sql_emission_windows.py:1187`: one window result column carrying its
/// own realization and provenance.
pub fn stage_column(
    read: &rows::StageColumn,
    index: i64,
    label: &str,
    terminal: rows::PlanRef,
    origin: Arc<WindowOrigin>,
    realization: Arc<Realization>,
) -> Arc<rows::StageColumn> {
    let _ = read; // every field of the read is replaced
    Arc::new(rows::StageColumn {
        position: index,
        name: label.to_owned(),
        terminal,
        scope: None,
        window: Some(origin),
        realization: Some(realization),
        field: None,
        source_port: None,
        literal: None,
        aggregate: None,
        mean: None,
    })
}

/// py: `_project/project_sql_emission_windows.py:1205`: this window result's own retained
/// logical tag and nullability.
pub fn result_value(window: &ProjectSQLWindow) -> Option<(String, BoolOrStr)> {
    let value_type = plan_windows::result_type(&window.source)
        .unwrap_or_else(|raised| panic!("{}: {}", raised.class, raised.message));
    grouping::known_type(&value_type)
}

/// py: `_project/project_sql_emission_windows.py:1218`: one window result's independently
/// established physical realization (see the Python docstring).
pub fn result_realization(
    family: &str,
    function: &str,
    arguments: &[Arc<WindowArgument>],
    retained: &(String, BoolOrStr),
) -> (Option<Arc<Realization>>, grouping::Problem) {
    #[cfg(feature = "forge-hooks")]
    if let Some(replaced) = crate::_project::forge_hooks::hook::<
        fn(
            &str,
            &str,
            &[Arc<WindowArgument>],
            &(String, BoolOrStr),
        ) -> (Option<Arc<Realization>>, grouping::Problem),
    >("windowing.result_realization")
    {
        return replaced(family, function, arguments, retained);
    }
    let (tag, nullable) = (retained.0.as_str(), &retained.1);
    let missing = || {
        (
            None,
            problem("PIE-B1004", "window_value_argument_type_missing"),
        )
    };
    if AGGREGATE.contains(&function) {
        let reads: Vec<&Arc<rows::StageColumn>> = arguments
            .iter()
            .filter_map(|item| item.read.as_ref())
            .collect();
        if reads.len() != arguments.len() || reads.len() > 1 {
            return missing();
        }
        let argument = reads.first().and_then(|read| read.realization.as_deref());
        return grouping::result_realization(family, function, argument, None, retained);
    }
    if RANKING.contains(&function) || function == "ntile" {
        if tag != "Int" || !matches!(nullable, BoolOrStr::Bool(false)) {
            return (
                None,
                problem("PIE-B1002", "internal_window_rank_result_not_non_null_int"),
            );
        }
        let (storage, bound) = if function == "ntile" {
            BUCKET_REALIZATION
                .iter()
                .find(|(f, _)| *f == family)
                .expect("KeyError: BUCKET_REALIZATION[family]")
                .1
        } else {
            let storage = RANK_STORAGE
                .iter()
                .find(|(f, _)| *f == family)
                .expect("KeyError: RANK_STORAGE[family]")
                .1;
            (storage, RANK_MAX)
        };
        let mut domain = rows::dict(&[("kind", "int_range"), ("min", "0")]);
        domain.insert("max".to_owned(), rows::str_value(&bound.to_string()));
        return (
            Some(Arc::new(Realization::new(
                "Int",
                rows::dict(&[("kind", storage)]),
                BoolOrStr::Bool(false),
                domain,
                Some((0, bound)),
            ))),
            None,
        );
    }
    if DISTRIBUTION.contains(&function) {
        if tag != "Float" {
            return (
                None,
                problem("PIE-B1002", "internal_window_distribution_result_not_float"),
            );
        }
        let storage = FLOAT_STORAGE
            .iter()
            .find(|(f, _)| *f == family)
            .expect("KeyError: FLOAT_STORAGE[family]")
            .1;
        return (
            Some(Arc::new(Realization::new(
                "Float",
                rows::dict(&[("kind", storage)]),
                BoolOrStr::Bool(truthy(nullable)),
                rows::dict(&[("kind", "float64")]),
                None,
            ))),
            None,
        );
    }
    let values: Vec<&Arc<WindowArgument>> = arguments
        .iter()
        .filter(|item| item.role == "value")
        .collect();
    let [value] = values.as_slice() else {
        return missing();
    };
    if value.read.is_none() == value.parameter.is_none() {
        return missing();
    }
    let default = arguments
        .iter()
        .find(|item| item.role == "default")
        .and_then(|item| match &item.parameter {
            Some(leaf) => Some(parameter_default(leaf)),
            None => item.literal.clone(),
        });
    if let Some(leaf) = &value.parameter {
        // A parameter value is its SIGNED (or float) anchor, never a column.
        let origin = if leaf.physical_type == "my_signed_int" {
            "literal"
        } else {
            "unsupported"
        };
        return resolved_value_result(
            family,
            &leaf.realization,
            origin,
            default.as_deref(),
            retained,
        );
    }
    let read = value.read.as_ref().expect("a value read");
    resolved_value_result(
        family,
        read.realization(),
        integer_origin(read),
        default.as_deref(),
        retained,
    )
}

/// py: `_project/project_sql_emission_windows.py:1292`
/// `int(default)`: the default is an exact integer literal's text here.
pub fn default_interval(default: Option<&str>) -> Option<(i128, i128)> {
    let default = default.filter(|d| *d != "NULL")?;
    if default == BINDING_DEFAULT {
        return Some((I64_MIN.into(), I64_MAX.into()));
    }
    let digits = default.trim_start_matches(['+', '-']);
    assert!(digits.bytes().all(|b| b.is_ascii_digit()), "int(default)");
    let number = literal_int(default);
    Some((number, number))
}

// MySQL widens a VARCHAR window result to accommodate the byte length of
// its default. A CTE reports BLOB above 512. The logical domain
// continues to count Unicode characters, independently of this width.
pub(super) fn mysql_default_length(carrier: &Realization, token: &str) -> Option<i64> {
    let length = rows::int_of(carrier.storage.get("length")?)?;
    let octets = match plain_default(token) {
        Some(text) => text.len(),
        None => token.strip_prefix("X'")?.strip_suffix('\'')?.len() / 2,
    };
    let octets = i64::try_from(octets).ok()?;
    let width = length.max(octets);
    if !(1..=512).contains(&width) || carrier.binding {
        return None;
    }
    rows::_text_result(
        "mysql",
        carrier,
        &carrier.nullable,
        carrier.domain.get("max_characters"),
    )?;
    Some(width)
}

/// `BINDING_DEFAULT`, with the characters of the Text that a binding gives.
pub(super) fn parameter_default(leaf: &rows::SQLParameterRead) -> String {
    match (leaf.realization.domain.get("max_characters")).and_then(rows::int_of) {
        Some(width) => format!("{BINDING_DEFAULT} {width}"),
        None => BINDING_DEFAULT.to_owned(),
    }
}

/// The Text result of a value whose `default` a header parameter gives (`parameter_default`):
/// as wide as the wider of the two, and without a width before a binding. A carrier without
/// one, such as string_agg, stays without one.
pub(super) fn binding_default_text(
    family: &str,
    carrier: &Realization,
    default: &str,
    nullable: &BoolOrStr,
) -> Option<Realization> {
    let most = rows::written_most(carrier);
    // As beside a literal (`mysql_default_length`), the value must be a VARCHAR or a CHAR.
    if family == "mysql" && !carrier.storage.contains_key("length") {
        return None;
    }
    let mut result = (*rows::deferred_text(family, carrier, nullable, most)?).clone();
    result.obligation = None;
    let width = |map: &rows::Dict, key: &str| map.get(key).and_then(rows::int_of);
    let held = width(&carrier.domain, "max_characters");
    let bound = default
        .strip_prefix(BINDING_DEFAULT)
        .and_then(|rest| rest.trim_start().parse::<i64>().ok());
    result.binding = carrier.binding || held.is_some() && bound.is_none();
    if let (Some(held), Some(bound)) = (held, bound) {
        (result.domain).insert(
            "max_characters".to_owned(),
            rows::int_value(held.max(bound)),
        );
        if family == "mysql" {
            let length = width(&carrier.storage, "length")?.max(bound);
            (length <= 16383).then_some(())?;
            (result.storage).insert("length".to_owned(), rows::int_value(length));
        }
    }
    Some(result.from_texts([carrier]))
}

/// py: `_project/project_sql_emission_windows.py:1302`
pub fn resolved_value_result(
    family: &str,
    carrier: &Realization,
    origin: &str,
    default: Option<&str>,
    retained: &(String, BoolOrStr),
) -> (Option<Arc<Realization>>, grouping::Problem) {
    let (tag, nullable) = (retained.0.as_str(), &retained.1);
    let refuse = |code: &str, detail: &str| (None, Some((code.to_owned(), detail.to_owned())));
    if tag != carrier.tag {
        return refuse("PIE-B1002", "internal_window_result_logical_type_drift");
    }
    if family == "mysql" && tag == "Bool" {
        if !rows::extended_expressions(family) {
            return refuse("PIE-B1002", "window_bool_result_not_admitted");
        }
        // MySQL returns the value of a TINYINT(1) or a computed Bool as an integer of its own.
        return (Some(rows::_bool(family, nullable)), None);
    }
    if tag == "Text"
        && let Some(default) = default.filter(|d| d.starts_with(BINDING_DEFAULT))
    {
        return match binding_default_text(family, carrier, default, nullable) {
            Some(result) => (Some(Arc::new(result)), None),
            None => refuse("PIE-B1003", "window_default_not_admitted"),
        };
    }
    if tag == "Text" {
        let width = text_default_width(default, family);
        if default.is_some_and(|d| d != "NULL") && width.is_none() {
            return refuse("PIE-B1003", "window_default_not_admitted");
        }
        let mut storage = carrier.storage.clone();
        if family == "mysql"
            && let Some(token) = default.filter(|d| *d != "NULL")
        {
            let Some(length) = mysql_default_length(carrier, token) else {
                return refuse("PIE-B1003", "window_default_not_admitted");
            };
            storage.insert("length".to_owned(), rows::int_value(length));
        }
        let mut domain = carrier.domain.clone();
        // A carrier without a width, such as string_agg, stays without one.
        if let Some(width) = width
            && domain.get("max_characters") != Some(&pyvalue::json::Value::Null)
        {
            let current = domain
                .get("max_characters")
                .and_then(|current| match current {
                    pyvalue::json::Value::Int(current) => Some(current.clone()),
                    _ => None,
                })
                .expect("int max_characters");
            domain.insert(
                "max_characters".to_owned(),
                pyvalue::json::Value::Int(current.max(width.into())),
            );
        }
        return (
            Some(Arc::new(
                Realization::new(tag, storage, nullable.clone(), domain, None)
                    .from_texts([carrier]),
            )),
            None,
        );
    }
    if tag != "Int" {
        return (
            Some(Arc::new(Realization::new(
                tag,
                carrier.storage.clone(),
                nullable.clone(),
                carrier.domain.clone(),
                None,
            ))),
            None,
        );
    }
    let (representation, problem) = resolved_integer_value_result(family, carrier, origin, default);
    let Some((storage, domain)) = representation else {
        return (None, problem);
    };
    let mut proof = rows::proven_int_bounds(carrier).expect("a proven Int value");
    if let Some((low, high)) = default_interval(default) {
        // resolved_integer_value_result refused a default outside signed 64 bits.
        proof = (proof.0.min(low as i64), proof.1.max(high as i64));
    }
    let mut result = Realization::new("Int", storage, nullable.clone(), domain, Some(proof));
    result.varies = carrier.varies;
    (Some(Arc::new(result)), None)
}

/// py: `_project/project_sql_emission_windows.py:1341`: one Int navigation or frame-value
/// result's storage and interval enclosure.
pub fn integer_value_result(
    family: &str,
    read: &rows::StageColumn,
    default: Option<&str>,
) -> (Option<(rows::Dict, rows::Dict)>, grouping::Problem) {
    resolved_integer_value_result(family, read.realization(), integer_origin(read), default)
}

/// py: `_project/project_sql_emission_windows.py:1356`: the existing materialization classes
/// used by MySQL's width law; `computed` is a value that the read relation computes.
pub fn integer_origin(read: &rows::StageColumn) -> &'static str {
    use pietto_plan::py::{SQLAnchorOrSQLUnary as AU, SQLNullOrSQLAnchorOrSQLUnary as C};
    if let Some(aggregate) = &read.aggregate {
        return if matches!(aggregate.kind.as_str(), "group_key" | "aggregate_result") {
            "aggregate"
        } else {
            "unsupported"
        };
    }
    if let Some(literal) = &read.literal {
        let mut value = match &literal.value {
            C::SQLNull(_) => return "unsupported",
            C::SQLAnchor(anchor) => AU::SQLAnchor(anchor.clone()),
            C::SQLUnary(unary) => AU::SQLUnary(unary.clone()),
        };
        while let AU::SQLUnary(unary) = value {
            value = unary.operand.clone();
        }
        let AU::SQLAnchor(anchor) = value else {
            unreachable!()
        };
        return if anchor.physical_type == "my_signed_int" {
            "literal"
        } else {
            "unsupported"
        };
    }
    match (&read.field, &read.window) {
        (Some(_), None) => "field",
        (None, Some(_)) => "window",
        (None, None) => "computed",
        _ => "unsupported",
    }
}

/// py: `_project/project_sql_emission_windows.py:1380`
pub fn resolved_integer_value_result(
    family: &str,
    realization: &Realization,
    origin: &str,
    default: Option<&str>,
) -> (Option<(rows::Dict, rows::Dict)>, grouping::Problem) {
    let refuse = |code: &str, detail: &str| (None, Some((code.to_owned(), detail.to_owned())));
    let bounds = rows::int_bounds(realization);
    let proof = rows::proven_int_bounds(realization);
    let kind = realization.storage.get("kind");
    let kind_is = |k: &str| kind.is_some_and(|v| rows::str_is(v, k));
    let extra = default_interval(default);
    let bound = default == Some(BINDING_DEFAULT);
    let number = if bound { None } else { extra.map(|e| e.0) };
    let (Some(bounds), Some(proof)) = (bounds, proof) else {
        return refuse("PIE-B1004", "window_value_argument_type_missing");
    };
    if number.is_some_and(|n| !(i128::from(I64_MIN) <= n && n <= i128::from(I64_MAX))) {
        return refuse("PIE-B1002", "window_default_out_of_range");
    }
    let (mut low, mut high) = (i128::from(bounds.0), i128::from(bounds.1));
    let (mut proof_low, mut proof_high) = (i128::from(proof.0), i128::from(proof.1));
    if let Some((a, b)) = extra {
        (low, high) = (low.min(a), high.max(b));
        (proof_low, proof_high) = (proof_low.min(a), proof_high.max(b));
    }
    let storage = if family == "postgres" {
        let Some(mut rank) = PG_INT_ORDER.iter().position(|k| kind_is(k)) else {
            return refuse("PIE-B1004", "window_value_argument_type_missing");
        };
        if bound {
            rank = 2;
        } else if let Some(number) = number {
            rank = rank.max(
                if i128::from(I32_MIN) <= number && number <= i128::from(i32_max()) {
                    1
                } else {
                    2
                },
            );
        }
        PG_INT_ORDER[rank]
    } else {
        let display_of =
            |table: &[(&str, i64)]| table.iter().find(|(k, _)| kind_is(k)).map(|(_, d)| *d);
        let signed = kind_is("my_signed_int").then_some(20);
        // A value that the read relation computes, a VALUES column, or an earlier window's
        // value of either.
        let computed = rows::extended_expressions(family)
            && (origin == "computed" || matches!(origin, "field" | "window") && signed.is_some());
        let mut display = match origin {
            "literal" => signed.map(|_| 21),
            "field" | "window" if !computed => display_of(MYSQL_DISPLAY),
            _ if computed || origin == "aggregate" => display_of(MYSQL_DISPLAY).or(signed),
            _ => None,
        };
        let Some(mut shown) = display.take() else {
            return refuse("PIE-B1002", "window_int_argument_not_admitted");
        };
        if bound {
            shown = shown.max(21);
        } else if let Some(number) = number {
            if number < 0 {
                return refuse("PIE-B1003", "window_default_not_admitted");
            }
            shown = shown.max(number.to_string().len() as i64 + 1);
        }
        if computed {
            // MySQL types this value by its expression or by the temporary table that holds it,
            // so the result stays a computed Int.
            "my_signed_int"
        } else if shown < MYSQL_BIGINT_DISPLAY {
            "my_int"
        } else {
            "my_bigint"
        }
    };
    let storage = rows::dict(&[("kind", storage)]);
    let limits = rows::signed_range(&storage).expect("an Int storage");
    if proof_low < i128::from(limits.0) || proof_high > i128::from(limits.1) {
        return refuse("PIE-B1002", "window_value_out_of_range");
    }
    let mut domain = rows::dict(&[("kind", "int_range")]);
    domain.insert("min".to_owned(), rows::str_value(&low.to_string()));
    domain.insert("max".to_owned(), rows::str_value(&high.to_string()));
    (Some((storage, domain)), None)
}

// py lines 1438-1449 (`plan_projection_type`, `plan_argument_type`): Python's dispatch by class
// identity is a match on the plan record's variant at the caller.

/// py: `_project/project_sql_emission_windows.py:1451`
/// One visible output reading one established window result port.
pub struct WindowProjectionColumn {
    pub ordinal: i64,
    pub export: Arc<ProjectSQLPort>,
    pub projection: Arc<ProjectSQLWindowProjection>,
    pub input_port: Arc<Ref>,
    pub read: Arc<rows::StageColumn>,
    pub symbol: Arc<SQLSymbol>,
    pub label: String,
    pub column: Arc<rows::StageColumn>,
}
impl WindowProjectionColumn {
    /// py: line 1463
    pub fn __repr__(&self) -> String {
        format!(
            "WindowProjectionColumn(ordinal={}, label={}, read=..., projection=...)",
            self.ordinal,
            _scalar(Some(&self.label)),
        )
    }
}

/// py: `_project/project_sql_emission_windows.py:1470`: realize one visible output that reads an
/// established window result (`terminal` is the caller's `terminal.ref`; `symbol` dropped).
pub fn build_projection(
    block: &ProjectSQLSelectBlock,
    projection: &Arc<ProjectSQLWindowProjection>,
    export: &Arc<ProjectSQLPort>,
    terminal: &Arc<Ref>,
    available: &rows::StageColumns,
    position: i64,
    label: &str,
) -> Result<Arc<WindowProjectionColumn>, Arc<Blocker>> {
    let fail = |detail: &str| Err(blocker("PIE-B1001", detail, &projection.r#ref, None));
    if !Arc::ptr_eq(&projection.block, &block.r#ref)
        || !Arc::ptr_eq(&projection.export, &export.r#ref)
    {
        return fail("internal_window_projection_drift");
    }
    let Some(read) = available.get(&rows::PlanRef::Project(projection.input.clone())) else {
        return fail("internal_window_projection_outside_result_scope");
    };
    if read.window.is_none() {
        return fail("internal_window_projection_reads_non_window_port");
    }
    Ok(Arc::new(WindowProjectionColumn {
        ordinal: position,
        export: export.clone(),
        projection: projection.clone(),
        input_port: projection.input.clone(),
        read: read.clone(),
        symbol: SQLSymbol::new(position + 1, export.r#ref.clone(), label),
        label: label.to_owned(),
        column: Arc::new(rows::StageColumn {
            position,
            name: label.to_owned(),
            terminal: terminal.clone().into(),
            ..(**read).clone()
        }),
    }))
}

/// py: `_project/project_sql_emission_windows.py:1507`
/// Validate the existing fixed window roles, without classifying new slots.
pub fn resolved_arguments(
    function: &str,
    arguments: &Value,
    records: &_CompiledRecords,
    family: &str,
) -> _Compiled<Vec<(String, WindowStatic)>> {
    #[cfg(feature = "forge-hooks")]
    let _caller = pietto_project_core::_project::forge_hooks::frame(
        "project_sql_emission_windows.resolved_arguments",
    );
    use pietto_ast::ast_nodes::LiteralValue as L;
    use pietto_project_base::_project::project_compiled_schema::{CompiledError, ScalarValue};
    let fail = |category: &str| SchemaError::Compiled(CompiledError::new(category));
    let python = |class| SchemaError::Python(class);
    let Some((_, arity)) = ARITY.iter().find(|(name, _)| *name == function) else {
        return Err(fail("COMPILED_WINDOW_ARITY"));
    };
    let count = grouping::_py_len(arguments)? as i64;
    if !(arity[0] <= count && count <= arity[1]) {
        return Err(fail("COMPILED_WINDOW_ARITY"));
    }
    // `for role, address in arguments`: each item unpacks into two.
    let mut pairs: Vec<(&Value, &Value)> = Vec::new();
    match arguments {
        Value::Tuple(items) => {
            for item in items {
                match item {
                    Value::Tuple(pair) if pair.len() == 2 => pairs.push((&pair[0], &pair[1])),
                    Value::Tuple(_) => return Err(python("ValueError")),
                    _ => return Err(python("TypeError")),
                }
            }
        }
        // A str argument list unpacks one-character strs into two: ValueError.
        _ => return Err(python("ValueError")),
    }
    let all: &[&str] = &["value", "offset", "default"];
    let expected: &[&str] = if function == "ntile" {
        &["bucket"]
    } else if RANKING.contains(&function) || DISTRIBUTION.contains(&function) {
        &[]
    } else if NAVIGATION.contains(&function) {
        &all[..pairs.len().min(3)]
    } else if AGGREGATE.contains(&function) {
        &all[..pairs.len().min(1)]
    } else {
        &["value", "position"][..pairs.len().min(2)]
    };
    let roles_hold = pairs.len() == expected.len()
        && pairs
            .iter()
            .zip(expected)
            .all(|((role, _), want)| matches!(role, Value::Str(r) if r == want));
    if !roles_hold {
        return Err(fail("COMPILED_WINDOW_ROLES"));
    }
    let aggregate = AGGREGATE.contains(&function);
    if aggregate && !aggregate_target(family, function) {
        return Err(fail("COMPILED_WINDOW_FUNCTION"));
    }
    let truthy = |value: &Value| match value {
        Value::None => false,
        Value::Bool(flag) => *flag,
        Value::Int(number) => *number != 0,
        Value::Str(text) => !text.is_empty(),
        Value::Path(text) => !text.is_empty(),
        Value::Tuple(items) => !items.is_empty(),
        Value::Address(_) | Value::Scalar(_) => true,
    };
    let mut result = Vec::new();
    for (role, address) in pairs {
        let Value::Str(role) = role else {
            unreachable!("the roles matched the expected strs")
        };
        let record = grouping::_py_at(records, address)?;
        let kind = grouping::_py_kind(address)?;
        if kind == "parameter_read" && aggregate {
            // An aggregate over a window reads only a direct field.
            return Err(fail("COMPILED_WINDOW_PARAMETER"));
        }
        if kind == "parameter_read" {
            // The same roles and tags emission admits for a header parameter.
            let declared = grouping::_py_at(records, record.get("parameter")?)?;
            let (tag, nullable) = (declared.get("tag")?, declared.get("nullable")?);
            let is = |text: &str| matches!(tag, Value::Str(t) if t == text);
            let refused = if role == "value" {
                !is("Int") && !is("Float")
            } else if role == "default" {
                !is("Int") && !is("Text")
            } else {
                !is("Int") || truthy(nullable)
            };
            if refused {
                return Err(fail("COMPILED_WINDOW_PARAMETER"));
            }
            if role != "value"
                && let Value::Str(tag) = tag
            {
                result.push((
                    role.clone(),
                    WindowStatic::Parameter {
                        tag: tag.clone(),
                        nullable: truthy(nullable),
                    },
                ));
            }
            continue;
        }
        if role == "value" {
            if kind != "read" {
                return Err(fail("COMPILED_WINDOW_VALUE"));
            }
            continue;
        }
        let scalar = || match record.get("value")? {
            Value::Scalar(scalar) => Ok(&scalar.value),
            _ => Err(python("AttributeError")),
        };
        let tag = || record.get("tag");
        // None is the default's NULL literal.
        let value: Option<&ScalarValue> = if kind == "null_literal" && role == "default" {
            None
        } else if kind == "literal"
            && (matches!(tag()?, Value::Str(t) if t == "Int")
                || role == "default"
                    && matches!(tag()?, Value::Str(t) if t == "Text")
                    && matches!(family, "postgres" | "mysql")
                    && matches!(scalar()?, ScalarValue::Str(text) if !text.contains('\0')))
        {
            Some(scalar()?)
        } else {
            return Err(fail("COMPILED_WINDOW_STATIC"));
        };
        if role != "default" {
            let floor = if role == "offset" { 0 } else { 1 };
            let Some(&ScalarValue::Int(number)) = value else {
                return Err(fail("COMPILED_WINDOW_STATIC"));
            };
            if number < floor {
                return Err(fail("COMPILED_WINDOW_STATIC"));
            }
            if family == "postgres" && number > i32_max() {
                return Err(fail("COMPILED_WINDOW_INT32"));
            }
        }
        // A default int is a record Int, an i64: always within I64_MIN..=I64_MAX.
        let site = grouping::_py_at(records, record.get("site")?)?;
        if !matches!(site.get("disposition")?, Value::Str(d) if d == "preserved_with_reason") {
            return Err(fail("COMPILED_WINDOW_STATIC_SLOT"));
        }
        let value = match value {
            None => L::None,
            Some(ScalarValue::Bool(flag)) => L::Bool(*flag),
            Some(ScalarValue::Int(number)) => L::Int(pyvalue::PyInt::from(*number)),
            Some(ScalarValue::Float(number)) => L::Float(*number),
            Some(ScalarValue::Decimal(number)) => L::Decimal(number.clone().into()),
            Some(ScalarValue::Str(text)) => L::Str(text.as_str().into()),
        };
        result.push((role.clone(), WindowStatic::Literal(value)));
    }
    Ok(result)
}

/// py: `_project/project_sql_emission_windows.py:1587`
#[derive(Debug)]
pub struct CompiledWindowSubject {
    pub r#ref: Arc<CompiledIRReference>,
    pub policy: Option<Arc<CompiledIRReference>>,
}
impl PartialEq for CompiledWindowSubject {
    /// Python identity (`eq=False` or a plain class).
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl Eq for CompiledWindowSubject {}
impl std::hash::Hash for CompiledWindowSubject {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(self, state)
    }
}

/// The lowering's pre-window reads, by read record address.
pub type CompiledReads = IndexMap<Address, Arc<rows::StageColumn>>;

/// The `FrameGuard` of one compiled window, whose bounds `compiled_specification` checks.
fn compiled_guard(
    records: &_CompiledRecords,
    specification: &Value,
    family: &str,
    function: &str,
    leaves: &mut dyn FnMut(&Address) -> _Compiled<Arc<rows::SQLParameterRead>>,
) -> _Compiled<Option<FrameGuard>> {
    use pietto_project_base::_project::project_compiled_schema::ScalarValue;
    let described = grouping::_py_at(records, specification)?.get("frame")?;
    if *described == Value::None {
        return Ok(None);
    }
    let bound = |bound: &Value| -> _Compiled<(Option<i128>, Option<Address>)> {
        let [kind, offset] = <[Value; 2]>::try_from(grouping::_py_iter(bound)?)
            .map_err(|_| SchemaError::Python("ValueError"))?;
        let Value::Str(kind) = kind else {
            return Err(SchemaError::Python("TypeError"));
        };
        let read = (offset.address().filter(|a| a.kind == "parameter_read")).cloned();
        let number = match &offset {
            Value::None => None,
            _ if read.is_some() => None,
            offset => match grouping::_py_at(records, offset)?.get("value")? {
                Value::Scalar(scalar) => match &scalar.value {
                    ScalarValue::Int(number) => Some(number.to_string()),
                    _ => None,
                },
                _ => None,
            },
        };
        Ok((distance(&kind, number.as_deref()), read))
    };
    let [_, start, end, _] = <[Value; 4]>::try_from(grouping::_py_iter(described)?)
        .map_err(|_| SchemaError::Python("ValueError"))?;
    let ((start, first), (end, last)) = (bound(&start)?, bound(&end)?);
    let Some(side) = guarded_side(family, function, start, end) else {
        return Ok(None);
    };
    let read = if side == FrameSide::Before {
        last
    } else {
        first
    };
    let parameter = read.as_ref().map(leaves).transpose()?;
    Ok(Some(FrameGuard { side, parameter }))
}

/// py: `_project/project_sql_emission_windows.py:1592`
/// Construct one effective OVER clause from closed resolved references; `leaves` gives each
/// header-parameter frame offset its placeholder leaf.
pub fn compiled_specification(
    plan: &CompiledSQLPlan,
    address: &Value,
    reads: &CompiledReads,
    definitions: &IndexMap<Address, Arc<WindowDefinition>>,
    leaves: &mut dyn FnMut(&Address) -> _Compiled<Arc<rows::SQLParameterRead>>,
) -> _Compiled<Arc<WindowSpecification>> {
    use pietto_project_base::_project::project_compiled_schema::{CompiledError, ScalarValue};
    use pietto_semantic::semantic::window_semantics::_WINDOW_FRAME_BOUND_CATEGORY_ORDER;
    let fail = |category: &str| Err(SchemaError::Compiled(CompiledError::new(category)));
    let key_error = || SchemaError::Python("KeyError");
    let records = &plan.ir.completed.root.records;
    let record = grouping::_py_at(records, address)?;
    let target = match records
        .get(&Address::new("target", 0))
        .ok_or_else(key_error)?
        .get("family")?
    {
        Value::Str(target) => target.clone(),
        _ => return Err(SchemaError::Python("TypeError")),
    };
    let target = target.as_str();
    let subject = |a: &Value| -> _Compiled<Arc<CompiledWindowSubject>> {
        let a = a.address().ok_or_else(key_error)?;
        Ok(Arc::new(CompiledWindowSubject {
            r#ref: plan.references.get(a).cloned().ok_or_else(key_error)?,
            policy: None,
        }))
    };
    let read = |a: &Value| {
        a.address()
            .and_then(|a| reads.get(a))
            .cloned()
            .ok_or_else(key_error)
    };
    let mut partitions = Vec::new();
    for a in grouping::_py_iter(record.get("partition")?)? {
        partitions.push((OrCompiled::Compiled(subject(&a)?), read(&a)?));
    }
    let mut orders = Vec::new();
    // A non-str direction or place of None fails the comparison law below.
    let mut comparable = true;
    for (i, item) in grouping::_py_iter(record.get("ordering")?)?
        .iter()
        .enumerate()
    {
        let [a, direction, nulls] = <[Value; 3]>::try_from(grouping::_py_iter(item)?)
            .map_err(|_| SchemaError::Python("ValueError"))?;
        let direction = match direction {
            Value::Str(direction) => direction,
            _ => {
                comparable = false;
                String::new()
            }
        };
        let nulls = compiled_nulls(&nulls);
        comparable &= nulls.is_some();
        orders.push(Arc::new(WindowOrderItem {
            position: i as i64,
            read: read(&a)?,
            direction,
            nulls: nulls.unwrap_or(NullOrder::Last),
            binding: OrCompiled::Compiled(subject(&a)?),
        }));
    }
    // Only an aggregate over a window may have no ORDER BY (compiled schema).
    if partitions
        .iter()
        .any(|(_, read)| !partition_key_admitted(read.realization(), target))
        || !comparable
        || orders.iter().any(|i| {
            !matches!(i.direction.as_str(), "asc" | "desc")
                || !order_key_admitted(i.read.realization(), target)
        })
    {
        return fail("COMPILED_WINDOW_COMPARISON");
    }
    let mut frame = None;
    let mut offsets = Vec::new();
    let described = record.get("frame")?;
    if *described != Value::None {
        let [unit, start, end, exclusion] = <[Value; 4]>::try_from(grouping::_py_iter(described)?)
            .map_err(|_| SchemaError::Python("ValueError"))?;
        let order: Vec<&str> = _WINDOW_FRAME_BOUND_CATEGORY_ORDER
            .iter()
            .map(|k| k.value())
            .collect();
        let rank = |bound: &Value| -> _Compiled<Option<usize>> {
            Ok(match grouping::_py_first(bound)? {
                Value::Str(kind) => order.iter().position(|k| *k == kind),
                _ => None,
            })
        };
        let (first, last) = (rank(&start)?, rank(&end)?);
        let (Some(first), Some(last)) = (first, last) else {
            return fail("COMPILED_WINDOW_FRAME_ORDER");
        };
        if first == order.len() - 1 || last == 0 || first > last {
            return fail("COMPILED_WINDOW_FRAME_ORDER");
        }
        let mut bounds = Vec::new();
        let mut parameters = [None, None];
        for (position, bound) in [&start, &end].into_iter().enumerate() {
            let [kind, literal] = <[Value; 2]>::try_from(grouping::_py_iter(bound)?)
                .map_err(|_| SchemaError::Python("ValueError"))?;
            let Value::Str(kind) = kind else {
                unreachable!("ranked above")
            };
            if let Some((_, spelling)) = BOUND_SPELLING.iter().find(|(k, _)| *k == kind) {
                if literal != Value::None {
                    return fail("COMPILED_WINDOW_FRAME_VALUE");
                }
                bounds.push((kind, (*spelling).to_owned()));
                continue;
            }
            let suffix = OFFSET_BOUNDS
                .iter()
                .find(|(k, _)| *k == kind)
                .map(|(_, s)| *s)
                .ok_or_else(key_error)?;
            if let Some(a) = literal.address().filter(|a| a.kind == "parameter_read") {
                let leaf = leaves(a)?;
                // A binding proves the offset's value; before it 1 stands for any but 0.
                let number = rows::bound_count(&leaf.realization).unwrap_or(1);
                bounds.push((kind.clone(), suffix.to_owned()));
                offsets.push((kind, i128::from(number)));
                parameters[position] = Some(leaf);
                continue;
            }
            let atom = grouping::_py_at(records, &literal)?;
            let number = match atom.get("value")? {
                Value::Scalar(scalar) => &scalar.value,
                _ => return Err(SchemaError::Python("AttributeError")),
            };
            let number = match number {
                ScalarValue::Int(number)
                    if literal.address().is_some_and(|a| a.kind == "literal")
                        && matches!(atom.get("tag")?, Value::Str(tag) if tag == "Int")
                        && *number >= 0
                        && matches!(
                            grouping::_py_at(records, atom.get("site")?)?.get("disposition")?,
                            Value::Str(d) if d == "preserved_with_reason"
                        ) =>
                {
                    *number
                }
                _ => return fail("COMPILED_WINDOW_FRAME_OFFSET"),
            };
            bounds.push((kind.clone(), format!("{number} {suffix}")));
            offsets.push((kind, i128::from(number)));
        }
        let exclusion = match exclusion {
            Value::None => None,
            Value::Str(text) => Some(
                [
                    WindowFrameExclusion::NoOthers,
                    WindowFrameExclusion::CurrentRow,
                    WindowFrameExclusion::Group,
                    WindowFrameExclusion::Ties,
                ]
                .into_iter()
                .find(|e| e.value() == text)
                .ok_or(SchemaError::Python("ValueError"))?,
            ),
            _ => return Err(SchemaError::Python("ValueError")),
        };
        let [start, end]: [(String, String); 2] = bounds.try_into().expect("two bounds");
        let built = Arc::new(WindowFrameSpec {
            unit: match unit {
                Value::Str(unit) => unit,
                _ => return Err(SchemaError::Python("TypeError")),
            },
            start,
            end,
            exclusion,
            parameters,
        });
        if frame_problem(Some(&built), target).is_some()
            || offset_range_problem(Some(&built), &orders, target).is_some()
            || range_arithmetic_problem(Some(&built), &offsets, &orders).is_some()
        {
            return fail("COMPILED_WINDOW_FRAME_DOMAIN");
        }
        frame = Some(built);
    }
    let named = record.get("named")?;
    let definition = match named {
        Value::None => None,
        named => Some(
            named
                .address()
                .and_then(|a| definitions.get(a))
                .ok_or_else(key_error)?,
        ),
    };
    let specification = WindowSpecification {
        partitions,
        orders,
        frame,
        symbol: definition.map(|d| d.symbol.clone()),
        parent: None,
    };
    if let Some(definition) = definition
        && !same_specification(&specification, &definition.specification)
    {
        return fail("COMPILED_WINDOW_NAMED_SPECIFICATION");
    }
    Ok(Arc::new(specification))
}

/// `str(value)` of a static window argument (a record scalar).
pub fn static_text(value: &pietto_ast::ast_nodes::LiteralValue) -> String {
    use pietto_ast::ast_nodes::LiteralValue as L;
    match value {
        L::None => "None".to_owned(),
        L::Bool(flag) => if *flag { "True" } else { "False" }.to_owned(),
        L::Int(number) => number.decimal_unlimited(),
        L::Float(number) => pyvalue::float::repr(*number),
        L::Decimal(number) => number.format_f(),
        L::Str(text) => text.to_string(),
        L::Date(_) | L::DateTime(_) => unreachable!("a record scalar is never a date"),
    }
}

/// py: `_project/project_sql_emission_windows.py:1675`
/// Build fresh window occurrences with original arguments and target laws; `leaves` gives each
/// header-parameter argument and frame offset its placeholder leaf.
pub fn build_compiled_stage(
    plan: &CompiledSQLPlan,
    record: &pietto_project_base::_project::project_compiled_schema::Record,
    reads: &CompiledReads,
    leaves: &mut dyn FnMut(&Address) -> _Compiled<Arc<rows::SQLParameterRead>>,
) -> _Compiled<(IndexMap<Address, Arc<WindowColumn>>, Arc<WindowStage>)> {
    use pietto_project_base::_project::project_compiled_schema::CompiledError;
    let fail = |category: &str| Err(SchemaError::Compiled(CompiledError::new(category)));
    let key_error = || SchemaError::Python("KeyError");
    let (records, refs) = (&plan.ir.completed.root.records, &plan.references);
    let reference = |a: &Address| refs.get(a).cloned().ok_or_else(key_error);
    let family = match records
        .get(&Address::new("target", 0))
        .ok_or_else(key_error)?
        .get("family")?
    {
        Value::Str(family) => family.clone(),
        _ => return Err(SchemaError::Python("TypeError")),
    };
    let family = family.as_str();
    let facts: std::collections::HashMap<&Address, _> = (plan.ir.completed.facts.iter())
        .map(|f| (&*f.address, f))
        .collect();
    let mut definitions: IndexMap<Address, Arc<WindowDefinition>> = IndexMap::new();
    for address in grouping::_py_iter(record.get("definitions")?)? {
        let described = grouping::_py_at(records, &address)?;
        let specification = compiled_specification(
            plan,
            described.get("specification")?,
            reads,
            &definitions,
            leaves,
        )?;
        let (Value::Int(index), Value::Str(label)) =
            (described.get("ordinal")?, described.get("label")?)
        else {
            return Err(SchemaError::Python("TypeError"));
        };
        let address = address.address().ok_or_else(key_error)?;
        let symbol = SQLSymbol::new(*index, reference(address)?, label.clone());
        definitions.insert(
            address.clone(),
            Arc::new(WindowDefinition {
                index: *index,
                symbol,
                label: label.clone(),
                specification,
                named_use: OrCompiled::Compiled(Arc::new(CompiledWindowSubject {
                    r#ref: reference(address)?,
                    policy: None,
                })),
            }),
        );
    }
    let mut columns: IndexMap<Address, Arc<WindowColumn>> = IndexMap::new();
    for (position, address) in grouping::_py_iter(record.get("outputs")?)?
        .iter()
        .enumerate()
    {
        let position = position as i64;
        let value = grouping::_py_at(records, grouping::_py_at(records, address)?.get("source")?)?;
        if value.address.kind != "window_value" {
            continue;
        }
        let address = address.address().ok_or_else(key_error)?;
        let function = match value.get("function")? {
            Value::Str(function) => function.clone(),
            _ => return Err(SchemaError::Python("TypeError")),
        };
        let function = function.as_str();
        let pairs = value.get("arguments")?;
        let fixed = resolved_arguments(function, pairs, records, family)?;
        let fact = facts.get(address).ok_or_else(key_error)?;
        let text = fact.value_type.resolved_type.name == "Text";
        let mut arguments = Vec::new();
        for (i, pair) in grouping::_py_iter(pairs)?.iter().enumerate() {
            let [role, a] = <[Value; 2]>::try_from(grouping::_py_iter(pair)?)
                .map_err(|_| SchemaError::Python("ValueError"))?;
            let Value::Str(role) = role else {
                return Err(SchemaError::Python("TypeError"));
            };
            let a = a.address().ok_or(SchemaError::Python("AttributeError"))?;
            let mut argument = WindowArgument {
                position: i as i64,
                role: role.clone(),
                read: None,
                literal: None,
                parameter: None,
            };
            if a.kind == "parameter_read" {
                argument.parameter = Some(leaves(a)?);
            } else if role == "value" {
                argument.read = Some(reads.get(a).cloned().ok_or_else(key_error)?);
            } else {
                // `static[role]`: the last value of the role.
                let fixed = fixed
                    .iter()
                    .rev()
                    .find(|(r, _)| *r == role)
                    .map(|(_, v)| v)
                    .ok_or_else(key_error)?;
                let WindowStatic::Literal(fixed) = fixed else {
                    return Err(SchemaError::Python("TypeError"));
                };
                argument.literal = if matches!(fixed, pietto_ast::ast_nodes::LiteralValue::None) {
                    Some("NULL".to_owned())
                } else if role == "default" && text {
                    _text_literal(Some(&PyValue::from(fixed)), Some(family))
                } else {
                    Some(static_text(fixed))
                };
            }
            arguments.push(Arc::new(argument));
        }
        // The guard stands before the frame, and so does its placeholder.
        let guard = compiled_guard(
            records,
            value.get("specification")?,
            family,
            function,
            leaves,
        )?;
        let specification = compiled_specification(
            plan,
            value.get("specification")?,
            reads,
            &definitions,
            leaves,
        )?;
        if FRAME_INSENSITIVE.contains(&function) && specification.frame.is_some()
            || FRAME_VALUE.contains(&function) && specification.frame.is_none()
            || excluded_ties_problem(family, function, &arguments, specification.frame.as_deref())
                .is_some()
        {
            return fail("COMPILED_WINDOW_FRAME_POLICY");
        }
        if AGGREGATE.contains(&function)
            && aggregate_argument_problem(family, function, &arguments).is_some()
        {
            return fail("COMPILED_WINDOW_ARGUMENT");
        }
        let retained = (
            fact.value_type.resolved_type.name.clone(),
            VALUE_NULLABILITY(fact.value_type.nullability),
        );
        let (expected, problem) = result_realization(family, function, &arguments, &retained);
        let realization = match (problem, expected) {
            (None, Some(expected)) => {
                let realization = fact
                    .realization
                    .clone()
                    .ok_or(SchemaError::Python("AttributeError"))?;
                ((
                    &expected.tag,
                    &expected.storage,
                    &expected.nullable,
                    &expected.domain,
                ) == (
                    &realization.tag,
                    &realization.storage,
                    &realization.nullable,
                    &realization.domain,
                ))
                    .then_some(realization)
            }
            _ => None,
        };
        let Some(realization) = realization else {
            return fail("COMPILED_WINDOW_RESULT");
        };
        let port = plan.ports.get(address).ok_or_else(key_error)?;
        let window = reference(&value.address)?;
        // `next(...)`: a window without its policy is Python's uncaught StopIteration.
        let policy = plan
            .window_policies
            .iter()
            .find(|p| Arc::ptr_eq(&p.window, &window))
            .unwrap_or_else(|| panic!("StopIteration"));
        let subject: WindowObject = OrCompiled::Compiled(Arc::new(CompiledWindowSubject {
            r#ref: window,
            policy: Some(policy.r#ref.clone()),
        }));
        let inputs = grouping::_py_iter(value.get("inputs")?)?
            .iter()
            .map(|p| Ok(reference(p.address().ok_or_else(key_error)?)?.into()))
            .collect::<_Compiled<Vec<rows::PlanRef>>>()?;
        let selected = match value.get("selected")? {
            Value::Bool(selected) => *selected,
            _ => return Err(SchemaError::Python("TypeError")),
        };
        let name = port.identity.name.clone();
        let origin = Arc::new(WindowOrigin {
            kind: "window_result".to_owned(),
            window: subject.clone(),
            result: port.r#ref.clone().into(),
            inputs: inputs.clone(),
            function: Some(function.to_owned()),
            selected,
            definition: None,
            policy: Some(OrCompiled::Compiled(policy.clone())),
        });
        let Some(anchor) = result_anchor(&specification, &arguments) else {
            return fail("COMPILED_WINDOW_ANCHOR");
        };
        let terminal = stage_column(
            &anchor,
            position,
            &name,
            port.r#ref.clone().into(),
            origin,
            realization,
        );
        let (argument_cast, result_cast) = aggregate_casts(family, function, &arguments);
        columns.insert(
            address.clone(),
            Arc::new(WindowColumn {
                or_zero: or_zero(function, &arguments, &specification),
                ordinal: position,
                export: OrCompiled::Compiled(port.clone()),
                window: subject,
                function: function.to_owned(),
                arguments,
                specification,
                inputs,
                symbol: SQLSymbol::new(position, port.r#ref.clone(), name.clone()),
                label: name,
                column: terminal,
                selected,
                argument_cast,
                result_cast,
                guard,
            }),
        );
    }
    let stage = Arc::new(WindowStage {
        r#ref: reference(&record.address)?.into(),
        definitions: definitions.into_values().collect(),
        columns: columns.values().cloned().collect(),
    });
    Ok((columns, stage))
}

/// `bool(nullable)`: a str nullability is truthy unless empty.
fn truthy(nullable: &BoolOrStr) -> bool {
    match nullable {
        BoolOrStr::Bool(b) => *b,
        BoolOrStr::Str(s) => !s.is_empty(),
    }
}
