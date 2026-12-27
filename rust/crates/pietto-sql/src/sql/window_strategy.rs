//! Mirror of `pietto.sql.window_strategy` (`src/pietto/sql/window_strategy.py`, 666 lines; Pietto 191f0eed).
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

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use pietto_ir::ir::model::{
    ExpressionIR, NamedWindowDeclarationIR, NamedWindowLocalSpecIR, NamedWindowOccurrenceIR,
    NullabilityIR, RelationIR, WindowFrameBoundIR, WindowFrameBoundKindIR, WindowFrameIR,
    WindowFrameUnitIR, WindowSpecIR, WindowUseKindIR,
};
use pietto_semantic::semantic::window_semantics::{FrameSide, frame_side, postgres_misreads_ties};

use crate::sql::expressions::int_value;
use crate::sql::mysql_expressions::is_builtin;
use crate::sql::render::{SqlResultOf, value_error};

/// py: `sql/window_strategy.py:37`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowTargetDialect {
    /// `POSTGRESQL`
    Postgresql,
    /// `MYSQL`
    Mysql,
}
impl WindowTargetDialect {
    pub const ALL: &'static [Self] = &[Self::Postgresql, Self::Mysql];
    pub fn value(self) -> &'static str {
        match self {
            Self::Postgresql => "postgresql",
            Self::Mysql => "mysql",
        }
    }
}
impl PartialOrd for WindowTargetDialect {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowTargetDialect {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `sql/window_strategy.py:42`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NamedWindowLoweringStrategy {
    /// `NATIVE_PRESERVE`
    NativePreserve,
    /// `NATIVE_REORDER`
    NativeReorder,
    /// `INLINE_EXACT`
    InlineExact,
    /// `NOT_LOWERABLE`
    NotLowerable,
}
impl NamedWindowLoweringStrategy {
    pub const ALL: &'static [Self] = &[
        Self::NativePreserve,
        Self::NativeReorder,
        Self::InlineExact,
        Self::NotLowerable,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::NativePreserve => "native_preserve",
            Self::NativeReorder => "native_reorder",
            Self::InlineExact => "inline_exact",
            Self::NotLowerable => "not_lowerable",
        }
    }
}
impl PartialOrd for NamedWindowLoweringStrategy {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for NamedWindowLoweringStrategy {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `sql/window_strategy.py:49`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowTargetEvidenceKind {
    /// `INLINE_CAPABILITY`
    InlineCapability,
    /// `FRAME_SHAPE`
    FrameShape,
    /// `EXCLUSION`
    Exclusion,
    /// `NULL_TREATMENT`
    NullTreatment,
    /// `NTH_DIRECTION`
    NthDirection,
    /// `USE_KIND`
    UseKind,
    /// `DECLARATION_GRAPH`
    DeclarationGraph,
    /// `FORWARD_REFERENCE`
    ForwardReference,
    /// `FRAMED_BASE`
    FramedBase,
    /// `EFFECTIVE_DEFAULT`
    EffectiveDefault,
}
impl WindowTargetEvidenceKind {
    pub const ALL: &'static [Self] = &[
        Self::InlineCapability,
        Self::FrameShape,
        Self::Exclusion,
        Self::NullTreatment,
        Self::NthDirection,
        Self::UseKind,
        Self::DeclarationGraph,
        Self::ForwardReference,
        Self::FramedBase,
        Self::EffectiveDefault,
    ];
    pub fn value(self) -> &'static str {
        match self {
            Self::InlineCapability => "inline_capability",
            Self::FrameShape => "frame_shape",
            Self::Exclusion => "exclusion",
            Self::NullTreatment => "null_treatment",
            Self::NthDirection => "nth_direction",
            Self::UseKind => "use_kind",
            Self::DeclarationGraph => "declaration_graph",
            Self::ForwardReference => "forward_reference",
            Self::FramedBase => "framed_base",
            Self::EffectiveDefault => "effective_default",
        }
    }
}
impl PartialOrd for WindowTargetEvidenceKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowTargetEvidenceKind {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `sql/window_strategy.py:62`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowTargetEvidenceOutcome {
    /// `SUPPORTED`
    Supported,
    /// `UNSUPPORTED`
    Unsupported,
}
impl WindowTargetEvidenceOutcome {
    pub const ALL: &'static [Self] = &[Self::Supported, Self::Unsupported];
    pub fn value(self) -> &'static str {
        match self {
            Self::Supported => "supported",
            Self::Unsupported => "unsupported",
        }
    }
}
impl PartialOrd for WindowTargetEvidenceOutcome {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for WindowTargetEvidenceOutcome {
    /// A StrEnum orders as its str value.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value().cmp(other.value())
    }
}

/// py: `sql/window_strategy.py:68`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowTargetEvidence {
    pub kind: crate::sql::window_strategy::WindowTargetEvidenceKind,
    pub outcome: crate::sql::window_strategy::WindowTargetEvidenceOutcome,
    pub detail: String,
    pub occurrence_ordinal: Option<i64>,
    pub capability_fact:
        Option<std::sync::Arc<pietto_semantic::semantic::capability_facts::CapabilityFact>>,
}
impl WindowTargetEvidence {
    /// py: line 75 (the type checks are the Rust types').
    pub fn __post_init__(&self) -> SqlResultOf<()> {
        if self.detail.is_empty() {
            return Err(value_error(
                "window target evidence detail must be nonempty",
            ));
        }
        if self.occurrence_ordinal.is_some_and(|ordinal| ordinal < 0) {
            return Err(value_error(
                "window target evidence ordinal must be nonnegative",
            ));
        }
        if self.kind == WindowTargetEvidenceKind::InlineCapability {
            if self.outcome == WindowTargetEvidenceOutcome::Supported
                && self.capability_fact.is_none()
            {
                return Err(value_error(
                    "supported inline evidence must retain its exact fact",
                ));
            }
        } else if self.capability_fact.is_some() {
            return Err(value_error(
                "non-capability evidence forbids a capability fact",
            ));
        }
        Ok(())
    }
}

/// py: `sql/window_strategy.py:101`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InlineWindowTargetDecision {
    pub dialect: crate::sql::window_strategy::WindowTargetDialect,
    pub call: std::sync::Arc<pietto_ir::ir::model::WindowCallIR>,
    pub evidence: Vec<std::sync::Arc<crate::sql::window_strategy::WindowTargetEvidence>>,
}
impl InlineWindowTargetDecision {
    /// py: line 106 (the type checks are the Rust types').
    pub fn __post_init__(&self) -> SqlResultOf<()> {
        if self
            .evidence
            .first()
            .is_none_or(|item| item.kind != WindowTargetEvidenceKind::InlineCapability)
        {
            return Err(value_error(
                "inline window decision requires capability evidence first",
            ));
        }
        Ok(())
    }
    /// py: line 123
    pub fn supported(&self) -> bool {
        self.evidence
            .iter()
            .all(|item| item.outcome == WindowTargetEvidenceOutcome::Supported)
    }
    /// py: line 130
    pub fn failure_reason(&self) -> Option<String> {
        self.evidence
            .iter()
            .find(|item| item.outcome == WindowTargetEvidenceOutcome::Unsupported)
            .map(|item| item.detail.clone())
    }
}

/// py: `sql/window_strategy.py:142`
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NamedWindowLoweringDecision {
    pub relation: std::sync::Arc<pietto_ir::ir::model::RelationIR>,
    pub dialect: crate::sql::window_strategy::WindowTargetDialect,
    pub strategy: crate::sql::window_strategy::NamedWindowLoweringStrategy,
    pub reachable_declarations: Vec<std::sync::Arc<pietto_ir::ir::model::NamedWindowDeclarationIR>>,
    pub emission_declarations: Vec<std::sync::Arc<pietto_ir::ir::model::NamedWindowDeclarationIR>>,
    pub inline_decisions:
        Vec<std::sync::Arc<crate::sql::window_strategy::InlineWindowTargetDecision>>,
    pub evidence: Vec<std::sync::Arc<crate::sql::window_strategy::WindowTargetEvidence>>,
    pub reason: Option<String>,
}
impl NamedWindowLoweringDecision {
    /// py: line 152 (the type checks are the Rust types').
    pub fn __post_init__(&self) -> SqlResultOf<()> {
        if self.strategy == NamedWindowLoweringStrategy::NotLowerable {
            if self.reason.as_deref().is_none_or(str::is_empty) {
                return Err(value_error("not-lowerable decisions require a reason"));
            }
            if !self.emission_declarations.is_empty() {
                return Err(value_error(
                    "not-lowerable decisions forbid emission declarations",
                ));
            }
        } else if self.reason.is_some() {
            return Err(value_error(
                "lowerable named window decisions forbid a reason",
            ));
        }
        match self.strategy {
            NamedWindowLoweringStrategy::InlineExact if !self.emission_declarations.is_empty() => {
                Err(value_error("inline decisions forbid native declarations"))
            }
            NamedWindowLoweringStrategy::NativePreserve
                if self.emission_declarations != self.reachable_declarations =>
            {
                Err(value_error(
                    "native preserve decisions require source order",
                ))
            }
            NamedWindowLoweringStrategy::NativeReorder
                if self.emission_declarations
                    != _stable_topological_order(&self.reachable_declarations)? =>
            {
                Err(value_error(
                    "native reorder decisions require stable topology",
                ))
            }
            _ => Ok(()),
        }
    }
}

/// py: `sql/window_strategy.py:196`
pub fn decide_inline_window_target(
    call: &std::sync::Arc<pietto_ir::ir::model::WindowCallIR>,
    dialect: crate::sql::window_strategy::WindowTargetDialect,
) -> crate::sql::render::SqlResultOf<
    std::sync::Arc<crate::sql::window_strategy::InlineWindowTargetDecision>,
> {
    use pietto_semantic::semantic::{capability_facts, capability_lookup, capability_windows};
    let key = std::sync::Arc::new(capability_facts::CapabilityKey {
        domain: capability_facts::CapabilityDomain::WindowFunction,
        subject: Some(call.identity.name.clone()),
        operation: Some("lowering".to_owned()),
        operands: capability_windows::_lowering_operands(&call.identity.name, dialect.value())
            .into_iter()
            .map(str::to_owned)
            .collect(),
        context: Some("window_lowering".to_owned()),
        dialect: Some(dialect.value().to_owned()),
        extension: None,
    });
    let (facts, complete, unknown_reason) = capability_windows::window_lookup_inputs(&key);
    let lookup = capability_lookup::lookup_capability(&key, facts, complete, unknown_reason)
        .map_err(crate::sql::render::from_py_error)?;
    let capability_fact = match lookup {
        capability_lookup::CapabilityLookupResult::Found(found) => Some(found.fact.clone()),
        _ => None,
    };
    let capability_supported = capability_fact
        .as_ref()
        .is_some_and(|fact| fact.support == capability_facts::CapabilitySupport::Supported);
    let postgres = dialect == WindowTargetDialect::Postgresql;
    let mut evidence = vec![std::sync::Arc::new(WindowTargetEvidence {
        kind: WindowTargetEvidenceKind::InlineCapability,
        outcome: if capability_supported {
            WindowTargetEvidenceOutcome::Supported
        } else {
            WindowTargetEvidenceOutcome::Unsupported
        },
        detail: if capability_supported {
            "exact inline lowering capability"
        } else {
            "missing exact inline lowering capability"
        }
        .to_owned(),
        occurrence_ordinal: None,
        capability_fact,
    })];
    let (frame_supported, frame_detail) = _frame_is_supported(call, dialect);
    evidence.push(_shape_evidence(
        WindowTargetEvidenceKind::FrameShape,
        frame_supported,
        &frame_detail,
        None,
    ));
    let (exclusion_supported, exclusion_detail) = _exclusion_is_supported(call, dialect);
    evidence.push(_shape_evidence(
        WindowTargetEvidenceKind::Exclusion,
        exclusion_supported,
        &exclusion_detail,
        None,
    ));
    let null_supported =
        call.null_treatment != Some(pietto_ir::ir::model::WindowNullTreatmentIR::IgnoreNulls);
    evidence.push(_shape_evidence(
        WindowTargetEvidenceKind::NullTreatment,
        null_supported,
        if null_supported {
            "effective NULL treatment is target-equivalent"
        } else if postgres {
            "PostgreSQL does not support IGNORE NULLS"
        } else {
            "MySQL does not execute IGNORE NULLS"
        },
        None,
    ));
    let direction_supported =
        call.nth_direction != Some(pietto_ir::ir::model::WindowNthDirectionIR::FromLast);
    evidence.push(_shape_evidence(
        WindowTargetEvidenceKind::NthDirection,
        direction_supported,
        if direction_supported {
            "effective nth direction is target-equivalent"
        } else if postgres {
            "PostgreSQL does not support FROM LAST"
        } else {
            "MySQL does not execute FROM LAST"
        },
        None,
    ));
    let decision = InlineWindowTargetDecision {
        dialect,
        call: call.clone(),
        evidence,
    };
    decision.__post_init__()?;
    Ok(std::sync::Arc::new(decision))
}

/// py: `sql/window_strategy.py:293`: exactly one relation-level named strategy with complete
/// evidence, or None when no projection uses a named window.
pub fn decide_named_window_lowering(
    relation: &Arc<RelationIR>,
    dialect: WindowTargetDialect,
) -> SqlResultOf<Option<Arc<NamedWindowLoweringDecision>>> {
    let calls: Vec<ExpressionIR> = relation
        .projections
        .iter()
        .map(|projection| &projection.expression)
        .filter(|expression| named_use_of(expression).is_some())
        .cloned()
        .collect();
    if calls.is_empty() {
        return Ok(None);
    }
    let reachable = _reachable_declarations(relation, &calls)?;
    let inline_decisions = calls
        .iter()
        .filter_map(|call| match call {
            ExpressionIR::WindowCallIR(call) => Some(decide_inline_window_target(call, dialect)),
            _ => None,
        })
        .collect::<SqlResultOf<Vec<_>>>()?;
    let mut evidence: Vec<Arc<WindowTargetEvidence>> = Vec::new();
    for named in calls.iter().filter_map(named_use_of) {
        let item = WindowTargetEvidence {
            kind: WindowTargetEvidenceKind::UseKind,
            outcome: WindowTargetEvidenceOutcome::Supported,
            detail: named.occurrence.kind.value().to_owned(),
            occurrence_ordinal: Some(named.occurrence.selected_output_ordinal),
            capability_fact: None,
        };
        item.__post_init__()?;
        evidence.push(Arc::new(item));
    }
    let (graph_supported, graph_detail) = _native_graph_is_supported(&reachable, dialect);
    evidence.push(_shape_evidence(
        WindowTargetEvidenceKind::DeclarationGraph,
        graph_supported,
        &graph_detail,
        None,
    ));
    evidence.push(_shape_evidence(
        WindowTargetEvidenceKind::ForwardReference,
        true,
        if dialect == WindowTargetDialect::Mysql {
            "mysql preserves source-order forward and backward references"
        } else {
            "postgresql uses stable base-first ordering"
        },
        None,
    ));
    let (copied_base_supported, copied_base_detail) =
        _copied_bases_are_supported(&reachable, &calls, dialect)?;
    evidence.push(_shape_evidence(
        WindowTargetEvidenceKind::FramedBase,
        copied_base_supported,
        &copied_base_detail,
        None,
    ));
    for call in &calls {
        let frame = &window_spec_of(call).frame;
        evidence.push(_shape_evidence(
            WindowTargetEvidenceKind::EffectiveDefault,
            true,
            if frame.as_ref().is_none_or(|frame| frame.frame_is_explicit) {
                "no effective frame extension required"
            } else {
                "emit exact use-local effective default frame"
            },
            named_use_of(call).map(|named| named.occurrence.selected_output_ordinal),
        ));
    }
    for item in &evidence {
        item.__post_init__()?;
    }
    let inline_supported = inline_decisions.iter().all(|item| item.supported());
    // ponytail: one uncopyable reference inlines every named use of the relation;
    // inline per reference only if mixed native and inline SQL is ever wanted.
    let native_supported = graph_supported && copied_base_supported && inline_supported;
    let (strategy, emission) = if native_supported && dialect == WindowTargetDialect::Mysql {
        (
            NamedWindowLoweringStrategy::NativePreserve,
            reachable.clone(),
        )
    } else if native_supported {
        (
            NamedWindowLoweringStrategy::NativeReorder,
            _stable_topological_order(&reachable)?,
        )
    } else if inline_supported {
        (NamedWindowLoweringStrategy::InlineExact, Vec::new())
    } else {
        (NamedWindowLoweringStrategy::NotLowerable, Vec::new())
    };
    let reason = (strategy == NamedWindowLoweringStrategy::NotLowerable).then(|| {
        inline_decisions
            .iter()
            .find(|item| !item.supported())
            .and_then(|item| item.failure_reason())
            .expect("an unsupported inline decision has a reason")
    });
    let decision = NamedWindowLoweringDecision {
        relation: relation.clone(),
        dialect,
        strategy,
        reachable_declarations: reachable,
        emission_declarations: emission,
        inline_decisions,
        evidence,
        reason,
    };
    decision.__post_init__()?;
    Ok(Some(Arc::new(decision)))
}

/// py: `sql/window_strategy.py:413`
pub fn window_runtime_semantically_equal(
    left: &std::sync::Arc<pietto_ir::ir::model::WindowCallIR>,
    right: &std::sync::Arc<pietto_ir::ir::model::WindowCallIR>,
) -> bool {
    use pietto_ir::ir::model::ExpressionIR;
    _runtime_semantic_value(&ExpressionIR::WindowCallIR(left.clone()))
        == _runtime_semantic_value(&ExpressionIR::WindowCallIR(right.clone()))
}

/// py: `sql/window_strategy.py:424`
pub fn _shape_evidence(
    kind: crate::sql::window_strategy::WindowTargetEvidenceKind,
    supported: bool,
    detail: &str,
    occurrence_ordinal: Option<i64>,
) -> std::sync::Arc<crate::sql::window_strategy::WindowTargetEvidence> {
    std::sync::Arc::new(WindowTargetEvidence {
        kind,
        outcome: if supported {
            WindowTargetEvidenceOutcome::Supported
        } else {
            WindowTargetEvidenceOutcome::Unsupported
        },
        detail: detail.to_owned(),
        occurrence_ordinal,
        capability_fact: None,
    })
}

/// py: `sql/window_strategy.py:443`
pub fn _offset_bounds(frame: &WindowFrameIR) -> Vec<Arc<WindowFrameBoundIR>> {
    use WindowFrameBoundKindIR as Kind;
    [&frame.start, &frame.end]
        .into_iter()
        .filter(|bound| matches!(bound.kind, Kind::OffsetPreceding | Kind::OffsetFollowing))
        .cloned()
        .collect()
}

/// py: `sql/window_strategy.py:458`
pub const MYSQL_GROUPS_OFFSET_REFUSAL: &str = "MySQL does not support GROUPS frames with an offset";

/// py: `sql/window_strategy.py:459`
pub const MYSQL_EXCLUDE_REFUSAL: &str = "MySQL does not support EXCLUDE CURRENT ROW, GROUP or TIES";

fn target_name(dialect: WindowTargetDialect) -> &'static str {
    match dialect {
        WindowTargetDialect::Postgresql => "PostgreSQL",
        WindowTargetDialect::Mysql => "MySQL",
    }
}

/// Why `dialect` does not take the RANGE offset of the window `spec`, if it has one: the offset is
/// counted from one Int key, and MySQL has no place for the second key that puts `None` last.
pub(crate) fn range_offset_refusal(
    spec: &WindowSpecIR,
    dialect: WindowTargetDialect,
) -> Option<String> {
    let frame = spec.frame.as_ref()?;
    if frame.unit != WindowFrameUnitIR::Range || _offset_bounds(frame).is_empty() {
        return None;
    }
    let target = target_name(dialect);
    let [key] = &spec.order_by[..] else {
        return Some(format!(
            "{target} RANGE offsets need exactly one `order by` key"
        ));
    };
    if !is_builtin(&key.expression, "Int") {
        return Some(format!("{target} RANGE offsets need an Int `order by` key"));
    }
    (dialect == WindowTargetDialect::Mysql
        && key.expression.value_type().nullability != NullabilityIR::NonNull)
        .then(|| {
            "MySQL RANGE offsets need an `order by` key that is never None: MySQL places None by \
             a second key, which such a frame does not take"
                .to_owned()
        })
}

/// py: `sql/window_strategy.py:473`
pub fn _frame_is_supported(
    call: &std::sync::Arc<pietto_ir::ir::model::WindowCallIR>,
    dialect: crate::sql::window_strategy::WindowTargetDialect,
) -> (bool, String) {
    use pietto_ir::ir::model::{ExpressionIR, StaticValue, WindowFrameUnitIR};
    let Some(frame) = &call.spec.frame else {
        return (true, "function has no applicable frame".to_owned());
    };
    let offsets = _offset_bounds(frame);
    let target_name = target_name(dialect);
    if let Some(refusal) = range_offset_refusal(&call.spec, dialect) {
        return (false, refusal);
    }
    if dialect == WindowTargetDialect::Mysql
        && frame.unit == WindowFrameUnitIR::Groups
        && !offsets.is_empty()
    {
        return (false, MYSQL_GROUPS_OFFSET_REFUSAL.to_owned());
    }
    if offsets.iter().any(|bound| {
        !matches!(&bound.offset, Some(ExpressionIR::LiteralIR(literal))
            if matches!(literal.value, StaticValue::Int(value) if value >= 0))
    }) {
        return (
            false,
            format!("{target_name} frame offsets require nonnegative Int literals"),
        );
    }
    (
        true,
        "effective frame shape is target-representable".to_owned(),
    )
}

/// A bound's distance from the current row, None where it is unbounded.
pub(crate) fn bound_distance(bound: &pietto_ir::ir::model::WindowFrameBoundIR) -> Option<i128> {
    use pietto_ir::ir::model::WindowFrameBoundKindIR as Kind;
    let offset = bound.offset.as_ref().and_then(int_value);
    match bound.kind {
        Kind::OffsetPreceding => offset.map(|offset| -offset),
        Kind::CurrentRow => Some(0),
        _ => offset,
    }
}

/// `frame_side` of the frame of an aggregate or a value function.
pub(crate) fn guarded_side(
    function: &str,
    spec: &pietto_ir::ir::model::WindowSpecIR,
) -> Option<FrameSide> {
    let framed = ["sum", "count", "avg", "min", "max"].contains(&function)
        || ["first_value", "last_value", "nth_value"].contains(&function);
    let frame = spec.frame.as_ref().filter(|_| framed)?;
    frame_side(bound_distance(&frame.start), bound_distance(&frame.end))
}

/// py: `sql/window_strategy.py:500`
pub fn _exclusion_is_supported(
    call: &std::sync::Arc<pietto_ir::ir::model::WindowCallIR>,
    dialect: crate::sql::window_strategy::WindowTargetDialect,
) -> (bool, String) {
    use pietto_ir::ir::model::{WindowFrameExclusionIR, WindowFrameUnitIR};
    let Some(frame) = &call.spec.frame else {
        return (
            true,
            "effective exclusion is target-representable".to_owned(),
        );
    };
    if dialect == WindowTargetDialect::Postgresql {
        let function = &call.identity.name;
        if frame.unit == WindowFrameUnitIR::Rows
            && frame.exclusion == WindowFrameExclusionIR::Ties
            && postgres_misreads_ties(
                function,
                call.arguments.get(1).and_then(int_value).unwrap_or(1),
                bound_distance(&frame.start),
                bound_distance(&frame.end),
            )
        {
            return (
                false,
                format!(
                    "PostgreSQL misreads {function} with EXCLUDE TIES over a ROWS frame that \
                     leaves out the current row; write `exclude group`, which keeps the same \
                     rows over such a frame"
                ),
            );
        }
        return (
            true,
            "effective exclusion is target-representable".to_owned(),
        );
    }
    let supported = frame.exclusion == WindowFrameExclusionIR::NoOthers;
    (
        supported,
        if supported {
            "mysql fixed NO OTHERS behavior is exact"
        } else {
            MYSQL_EXCLUDE_REFUSAL
        }
        .to_owned(),
    )
}

/// The named use of a window call, or None for any other expression.
pub fn named_use_of(
    expression: &ExpressionIR,
) -> Option<&std::sync::Arc<pietto_ir::ir::model::NamedWindowUseIR>> {
    match expression {
        ExpressionIR::WindowCallIR(call) => call.named_use.as_ref(),
        ExpressionIR::AggregateWindowCallIR(call) => call.named_use.as_ref(),
        _ => None,
    }
}

pub(crate) fn window_spec_of(
    expression: &ExpressionIR,
) -> &std::sync::Arc<pietto_ir::ir::model::WindowSpecIR> {
    match expression {
        ExpressionIR::WindowCallIR(call) => &call.spec,
        ExpressionIR::AggregateWindowCallIR(call) => &call.spec,
        _ => unreachable!("only window calls carry a window spec"),
    }
}

/// py: `sql/window_strategy.py:518`
pub fn _reachable_declarations(
    relation: &RelationIR,
    calls: &[ExpressionIR],
) -> SqlResultOf<Vec<Arc<NamedWindowDeclarationIR>>> {
    let by_occurrence: HashMap<&NamedWindowOccurrenceIR, &Arc<NamedWindowDeclarationIR>> = relation
        .named_windows
        .iter()
        .map(|item| (&*item.occurrence, item))
        .collect();
    let mut reachable: HashSet<&NamedWindowOccurrenceIR> = HashSet::new();
    let mut pending: Vec<&NamedWindowOccurrenceIR> = calls
        .iter()
        .filter_map(named_use_of)
        .map(|named| &*named.target)
        .collect();
    while let Some(occurrence) = pending.pop() {
        if reachable.contains(occurrence) {
            continue;
        }
        let Some(declaration) = by_occurrence.get(occurrence) else {
            return Err(value_error("named use target is absent from relation IR"));
        };
        reachable.insert(occurrence);
        if let Some(base) = &declaration.base {
            pending.push(&base.target);
        }
    }
    Ok(relation
        .named_windows
        .iter()
        .filter(|item| reachable.contains(&*item.occurrence))
        .cloned()
        .collect())
}

/// py: `sql/window_strategy.py:540`
pub fn _native_graph_is_supported(
    declarations: &[Arc<NamedWindowDeclarationIR>],
    dialect: WindowTargetDialect,
) -> (bool, String) {
    let occurrences: HashSet<&NamedWindowOccurrenceIR> =
        declarations.iter().map(|item| &*item.occurrence).collect();
    if declarations.iter().any(|item| {
        item.base
            .as_ref()
            .is_some_and(|base| !occurrences.contains(&*base.target))
    }) {
        return (
            false,
            "reachable named declaration closure is incomplete".to_owned(),
        );
    }
    (
        true,
        if dialect == WindowTargetDialect::Mysql {
            "source-order declaration graph is mysql-representable"
        } else {
            "declaration graph has a stable postgresql topological order"
        }
        .to_owned(),
    )
}

/// py: `sql/window_strategy.py:560`: the PostgreSQL/MySQL rules for a window that copies a
/// named base (no added PARTITION BY, ORDER BY only over an unordered base, no framed base).
pub fn _copied_bases_are_supported(
    declarations: &[Arc<NamedWindowDeclarationIR>],
    calls: &[ExpressionIR],
    dialect: WindowTargetDialect,
) -> SqlResultOf<(bool, String)> {
    let by_occurrence: HashMap<&NamedWindowOccurrenceIR, &Arc<NamedWindowDeclarationIR>> =
        declarations
            .iter()
            .map(|item| (&*item.occurrence, item))
            .collect();
    fn ordered<'a>(
        by_occurrence: &HashMap<&'a NamedWindowOccurrenceIR, &'a Arc<NamedWindowDeclarationIR>>,
        mut occurrence: &'a NamedWindowOccurrenceIR,
    ) -> SqlResultOf<bool> {
        let mut seen: HashSet<&NamedWindowOccurrenceIR> = HashSet::new();
        while by_occurrence[occurrence].local_spec.order_by.is_empty() {
            seen.insert(occurrence);
            let Some(base) = &by_occurrence[occurrence].base else {
                return Ok(false);
            };
            if seen.contains(&*base.target) {
                return Err(value_error(
                    "named declaration graph has no topological order",
                ));
            }
            occurrence = &base.target;
        }
        Ok(true)
    }
    let mut copies: Vec<(&NamedWindowOccurrenceIR, &Arc<NamedWindowLocalSpecIR>)> = declarations
        .iter()
        .filter_map(|item| {
            item.base
                .as_ref()
                .map(|base| (&*base.target, &item.local_spec))
        })
        .collect();
    copies.extend(
        calls
            .iter()
            .filter_map(named_use_of)
            .filter(|named| named.occurrence.kind == WindowUseKindIR::NamedExtended)
            .map(|named| (&*named.target, &named.local_spec)),
    );
    let target = dialect.value();
    for (base, local) in copies {
        if !local.partition_by.is_empty() {
            return Ok((
                false,
                format!("{target} cannot add PARTITION BY to a copied named base"),
            ));
        }
        if !local.order_by.is_empty() && ordered(&by_occurrence, base)? {
            return Ok((
                false,
                format!("{target} cannot add ORDER BY to an ordered named base"),
            ));
        }
        // Only the direct base can matter: a declaration copying a framed base fails here
        // itself, so no admitted copy inherits a frame.
        if by_occurrence[base].local_spec.frame.is_some() {
            return Ok((
                false,
                format!("{target} cannot copy a named base carrying a frame"),
            ));
        }
    }
    Ok((
        true,
        if dialect == WindowTargetDialect::Mysql {
            "mysql native inheritance admits the resolved graph"
        } else {
            "postgresql copied bases are frame-free"
        }
        .to_owned(),
    ))
}

/// py: `sql/window_strategy.py:617`
pub fn _stable_topological_order(
    declarations: &[Arc<NamedWindowDeclarationIR>],
) -> SqlResultOf<Vec<Arc<NamedWindowDeclarationIR>>> {
    let mut pending: Vec<Arc<NamedWindowDeclarationIR>> = declarations.to_vec();
    let mut emitted: Vec<Arc<NamedWindowDeclarationIR>> = Vec::new();
    let mut emitted_occurrences: HashSet<Arc<NamedWindowOccurrenceIR>> = HashSet::new();
    while !pending.is_empty() {
        let Some(index) = pending.iter().position(|item| {
            item.base
                .as_ref()
                .is_none_or(|base| emitted_occurrences.contains(&base.target))
        }) else {
            return Err(value_error(
                "named declaration graph has no topological order",
            ));
        };
        // `list.remove` drops the first equal item, which is the one found.
        let ready = pending.remove(index);
        emitted_occurrences.insert(ready.occurrence.clone());
        emitted.push(ready);
    }
    Ok(emitted)
}

/// py: `sql/window_strategy.py:640`
pub const _RUNTIME_PROVENANCE_FIELDS: &[&str] = &[
    "span",
    "named_use",
    "direction_is_explicit",
    "frame_is_explicit",
    "end_is_explicit",
    "exclusion_is_explicit",
    "null_treatment_is_explicit",
    "nth_direction_is_explicit",
];

/// py: `sql/window_strategy.py:652`
///
/// Python builds a tuple of each dataclass's class name and its fields but
/// `_RUNTIME_PROVENANCE_FIELDS`; here the expression is copied with each such field set to
/// one constant (a zero span, `false`, no named use), so `==` of two copies is `==` of the
/// two tuples.
pub fn _runtime_semantic_value(
    value: &pietto_ir::ir::model::ExpressionIR,
) -> pietto_ir::ir::model::ExpressionIR {
    use pietto_ir::ir::model::*;
    let span = || {
        Arc::new(SourceSpan {
            path: None,
            line: 0,
            column: 0,
            end_line: 0,
            end_column: 0,
        })
    };
    let all = |values: &[ExpressionIR]| {
        values
            .iter()
            .map(_runtime_semantic_value)
            .collect::<Vec<_>>()
    };
    let order_item = |item: &Arc<WindowOrderItemIR>| {
        Arc::new(WindowOrderItemIR {
            expression: _runtime_semantic_value(&item.expression),
            direction: item.direction,
            direction_is_explicit: false,
            nulls_first: item.nulls_first,
            span: span(),
        })
    };
    let bound = |bound: &Arc<WindowFrameBoundIR>| {
        Arc::new(WindowFrameBoundIR {
            kind: bound.kind,
            offset: bound.offset.as_ref().map(_runtime_semantic_value),
        })
    };
    let spec = |spec: &Arc<WindowSpecIR>| {
        Arc::new(WindowSpecIR {
            partition_by: all(&spec.partition_by),
            order_by: spec.order_by.iter().map(order_item).collect(),
            span: span(),
            frame: spec.frame.as_ref().map(|frame| {
                Arc::new(WindowFrameIR {
                    unit: frame.unit,
                    start: bound(&frame.start),
                    end: bound(&frame.end),
                    exclusion: frame.exclusion,
                    frame_is_explicit: false,
                    end_is_explicit: false,
                    exclusion_is_explicit: false,
                })
            }),
        })
    };
    match value {
        ExpressionIR::WindowCallIR(node) => ExpressionIR::WindowCallIR(Arc::new(WindowCallIR {
            span: span(),
            value_type: node.value_type.clone(),
            identity: node.identity.clone(),
            arguments: all(&node.arguments),
            spec: spec(&node.spec),
            null_treatment: node.null_treatment,
            null_treatment_is_explicit: false,
            nth_direction: node.nth_direction,
            nth_direction_is_explicit: false,
            named_use: None,
        })),
        ExpressionIR::AggregateWindowCallIR(node) => {
            ExpressionIR::AggregateWindowCallIR(Arc::new(AggregateWindowCallIR {
                span: span(),
                value_type: node.value_type.clone(),
                function: node.function.clone(),
                arguments: all(&node.arguments),
                spec: spec(&node.spec),
                named_use: None,
                or_zero: node.or_zero,
            }))
        }
        ExpressionIR::AggregateCallIR(node) => {
            ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
                span: span(),
                value_type: node.value_type.clone(),
                function: node.function.clone(),
                arguments: all(&node.arguments),
                order_by: node
                    .order_by
                    .iter()
                    .map(|item| {
                        Arc::new(OrderItemIR {
                            expression: _runtime_semantic_value(&item.expression),
                            direction: item.direction,
                            nulls_first: item.nulls_first,
                            span: span(),
                        })
                    })
                    .collect(),
                or_zero: node.or_zero,
            }))
        }
        ExpressionIR::LiteralIR(node) => ExpressionIR::LiteralIR(Arc::new(LiteralIR {
            span: span(),
            ..(**node).clone()
        })),
        ExpressionIR::FieldRefIR(node) => ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
            span: span(),
            ..(**node).clone()
        })),
        ExpressionIR::AnyFieldIR(node) => ExpressionIR::AnyFieldIR(Arc::new(AnyFieldIR {
            span: span(),
            ..(**node).clone()
        })),
        ExpressionIR::ExistsIR(node) => ExpressionIR::ExistsIR(Arc::new(ExistsIR {
            span: span(),
            connector: node.connector.as_ref().map(|connector| {
                Arc::new(ConnectorIR {
                    span: span(),
                    ..(**connector).clone()
                })
            }),
            predicate: _runtime_semantic_value(&node.predicate),
            captures: all(&node.captures),
            ..(**node).clone()
        })),
        ExpressionIR::ExpressionIRBase(node) => {
            ExpressionIR::ExpressionIRBase(Arc::new(ExpressionIRBase {
                span: span(),
                value_type: node.value_type.clone(),
            }))
        }
        other => match other.map_expression_fields(_runtime_semantic_value) {
            ExpressionIR::CallIR(node) => ExpressionIR::CallIR(Arc::new(CallIR {
                span: span(),
                ..(*node).clone()
            })),
            ExpressionIR::UnaryIR(node) => ExpressionIR::UnaryIR(Arc::new(UnaryIR {
                span: span(),
                ..(*node).clone()
            })),
            ExpressionIR::ConditionalIR(node) => {
                ExpressionIR::ConditionalIR(Arc::new(ConditionalIR {
                    span: span(),
                    ..(*node).clone()
                }))
            }
            ExpressionIR::MembershipIR(node) => {
                ExpressionIR::MembershipIR(Arc::new(MembershipIR {
                    span: span(),
                    ..(*node).clone()
                }))
            }
            ExpressionIR::CastIR(node) => ExpressionIR::CastIR(Arc::new(CastIR {
                span: span(),
                ..(*node).clone()
            })),
            ExpressionIR::BinaryIR(node) => ExpressionIR::BinaryIR(Arc::new(BinaryIR {
                span: span(),
                ..(*node).clone()
            })),
            ExpressionIR::ComparisonIR(node) => {
                ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
                    span: span(),
                    ..(*node).clone()
                }))
            }
            ExpressionIR::BetweenIR(node) => ExpressionIR::BetweenIR(Arc::new(BetweenIR {
                span: span(),
                ..(*node).clone()
            })),
            ExpressionIR::IsNullIR(node) => ExpressionIR::IsNullIR(Arc::new(IsNullIR {
                span: span(),
                ..(*node).clone()
            })),
            mapped => unreachable!("every other variant is matched above: {mapped:?}"),
        },
    }
}
