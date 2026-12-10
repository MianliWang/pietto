//! Mirror of `pietto.semantic.capability_windows` (`src/pietto/semantic/capability_windows.py`, 420 lines; Pietto 191f0eed).
//!
//! The fact tables come from `crate::generated::capability_tables` (see `capability_inventory`);
//! the import-time builders (`_none`, `_evidence`, `_freeze_windows`, `_signature_evidence`,
//! `_signature_fact`, `_lowering_fact`) have no Rust twin. `_lowering_operands` is ported:
//! `sql.window_strategy` calls it.

use std::sync::{Arc, LazyLock};

use crate::generated::capability_tables as tables;
use crate::semantic::capability_facts::{
    CapabilityDomain, CapabilityFact, CapabilityKey, CapabilityReasonCode, concat_facts,
    facts_from_rows,
};
use crate::semantic::capability_inventory::is_in;

const FREEZE: &str = "Window capabilities forbid exact duplicate facts";

pub const _WINDOW_IDENTITIES: &[&str] = &[
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
    "lag",
    "lead",
    "first_value",
    "last_value",
    "nth_value",
];

const LOCAL: &str = "mandatory_local_order";
const RESOLVED: &str = "mandatory_resolved_order";
const NAVIGATION: [&str; 7] = [
    "1..3",
    "bounded_value_optional_offset_default",
    "T",
    "any_nullable_0_2_or_default_omitted_2",
    "WINDOW",
    "window_result",
    LOCAL,
];

/// py: `_SIGNATURE_OPERANDS`
pub const _SIGNATURE_OPERANDS: &[(&str, [&str; 7])] = &[
    (
        "row_number",
        [
            "0",
            "no_argument",
            "Int",
            "non_null",
            "WINDOW",
            "window_result",
            LOCAL,
        ],
    ),
    (
        "rank",
        [
            "0",
            "no_argument",
            "Int",
            "non_null",
            "WINDOW",
            "window_result",
            LOCAL,
        ],
    ),
    (
        "dense_rank",
        [
            "0",
            "no_argument",
            "Int",
            "non_null",
            "WINDOW",
            "window_result",
            LOCAL,
        ],
    ),
    (
        "percent_rank",
        [
            "0",
            "no_argument",
            "Float",
            "non_null",
            "WINDOW",
            "window_result",
            LOCAL,
        ],
    ),
    (
        "cume_dist",
        [
            "0",
            "no_argument",
            "Float",
            "non_null",
            "WINDOW",
            "window_result",
            LOCAL,
        ],
    ),
    (
        "ntile",
        [
            "1",
            "positive_int_literal",
            "Int",
            "non_null",
            "WINDOW",
            "window_result",
            LOCAL,
        ],
    ),
    ("lag", NAVIGATION),
    ("lead", NAVIGATION),
    (
        "first_value",
        [
            "1",
            "bounded_value",
            "T",
            "nullable",
            "WINDOW",
            "window_result",
            RESOLVED,
        ],
    ),
    (
        "last_value",
        [
            "1",
            "bounded_value",
            "T",
            "nullable",
            "WINDOW",
            "window_result",
            RESOLVED,
        ],
    ),
    (
        "nth_value",
        [
            "2",
            "bounded_value_positive_int_literal",
            "T",
            "nullable",
            "WINDOW",
            "window_result",
            RESOLVED,
        ],
    ),
];

pub const _LOWERING_OPERANDS: &[&str] = &["WindowCallIR", "OVER", "partition_by", "order_by"];

pub const _NAVIGATION_LOWERING_OPERANDS: &[&str] = &[
    "WindowCallIR",
    "OVER",
    "partition_by",
    "order_by",
    "respect_nulls",
];

pub const _SIGNATURE_RESULT_TYPES: &[&str] = &["Int", "Float", "T"];

pub const _SIGNATURE_NULLABILITIES: &[&str] = &[
    "non_null",
    "nullable",
    "any_nullable_0_2_or_default_omitted_2",
];

/// py: `semantic/capability_windows.py:272`
pub fn _lowering_operands(subject: &str, dialect: &str) -> Vec<&'static str> {
    if ["lag", "lead"].contains(&subject) {
        return _NAVIGATION_LOWERING_OPERANDS.to_vec();
    }
    if ["first_value", "last_value", "nth_value"].contains(&subject) {
        let frame_shape = if dialect == "postgresql" {
            "rows_groups_offset_free_range_all_exclude"
        } else {
            "rows_offset_free_range_omitted_exclude"
        };
        let from_policy = if subject == "nth_value" {
            "from_first"
        } else {
            "from_forbidden"
        };
        let mut operands = _LOWERING_OPERANDS.to_vec();
        operands.extend([frame_shape, "respect_nulls", from_policy]);
        return operands;
    }
    _LOWERING_OPERANDS.to_vec()
}

/// py: `_WINDOW_SIGNATURE_FACTS`
pub static _WINDOW_SIGNATURE_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| facts_from_rows(&tables::WINDOWS_WINDOW_SIGNATURE_FACTS, FREEZE));

/// py: `_WINDOW_LOWERING_FACTS`
pub static _WINDOW_LOWERING_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| facts_from_rows(&tables::WINDOWS_WINDOW_LOWERING_FACTS, FREEZE));

/// py: `_WINDOW_CAPABILITY_FACTS`
pub static _WINDOW_CAPABILITY_FACTS: LazyLock<Vec<Arc<CapabilityFact>>> =
    LazyLock::new(|| concat_facts(&[&_WINDOW_SIGNATURE_FACTS, &_WINDOW_LOWERING_FACTS]));

/// py: `semantic/capability_windows.py:351`
pub fn _signature_schema_is_complete(key: &CapabilityKey) -> bool {
    if key.operation.as_deref() != Some("signature")
        || key.context.as_deref() != Some("window_signature")
        || key.dialect.is_some()
        || key.extension.is_some()
        || key.operands.len() != 7
    {
        return false;
    }
    let operands: Vec<&str> = key.operands.iter().map(String::as_str).collect();
    if !_SIGNATURE_RESULT_TYPES.contains(&operands[2])
        || !_SIGNATURE_NULLABILITIES.contains(&operands[3])
        || operands[4] != "WINDOW"
        || operands[5] != "window_result"
        || ![LOCAL, RESOLVED].contains(&operands[6])
    {
        return false;
    }
    _SIGNATURE_OPERANDS.iter().any(|(subject, signature)| {
        key.subject.as_deref() == Some(*subject) && signature[..2] == operands[..2]
    })
}

/// py: `semantic/capability_windows.py:384`
pub fn _lowering_schema_is_complete(key: &CapabilityKey) -> bool {
    let (Some(subject), Some(dialect)) = (key.subject.as_deref(), key.dialect.as_deref()) else {
        return false;
    };
    key.operation.as_deref() == Some("lowering")
        && key.context.as_deref() == Some("window_lowering")
        && key.extension.is_none()
        && is_in(Some(subject), _WINDOW_IDENTITIES)
        && ["postgresql", "mysql"].contains(&dialect)
        && key
            .operands
            .iter()
            .map(String::as_str)
            .eq(_lowering_operands(subject, dialect))
}

/// py: `semantic/capability_windows.py:395`: window facts, exact completeness, and bounded
/// uncertainty.
pub fn window_lookup_inputs(
    key: &CapabilityKey,
) -> (
    &'static [Arc<CapabilityFact>],
    bool,
    Option<CapabilityReasonCode>,
) {
    if key.domain != CapabilityDomain::WindowFunction {
        return (&[], false, None);
    }
    let (facts, complete): (&'static [Arc<CapabilityFact>], bool) = match key.context.as_deref() {
        Some("window_signature") => (&_WINDOW_SIGNATURE_FACTS, _signature_schema_is_complete(key)),
        Some("window_lowering") => (&_WINDOW_LOWERING_FACTS, _lowering_schema_is_complete(key)),
        _ => return (&[], false, Some(CapabilityReasonCode::NotEvidenced)),
    };
    (
        facts,
        complete,
        if complete {
            None
        } else {
            Some(CapabilityReasonCode::NotEvidenced)
        },
    )
}
