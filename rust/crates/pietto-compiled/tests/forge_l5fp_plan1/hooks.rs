//! The replacements of `test_execution_compiled_families.py`'s monkeypatches (lane l5fp-plan1,
//! iteration 3), by Python patch name (`<module tail>.<name>`, as `record_replay.py` records
//! them), installed through the `forge-hooks` seams of pietto-project-core and pietto-emit for the
//! one recorded call the test made under them (`replay::replay_hooked`).

use std::any::Any;
use std::sync::Arc;

use pietto_emit::_project::forge_hooks as emit_hooks;
use pietto_emit::_project::project_sql_emission_rows::{
    Cell, Realization, Resolved, resolved_comparison_realization, resolved_membership_realization,
};
use pietto_emit::py::BoolOrStr;
use pietto_project_base::_project::project_compiled_schema::{Address, Record};
use pietto_project_core::_project::forge_hooks as core_hooks;
use pietto_project_core::_project::project_completed_semantics::{
    _Compiled, _CompiledRecords, CompiledScalarFact,
};
use pietto_project_core::ports::CompletionPort;
use pyvalue::json::Value as Json;

use crate::forge_l5fp_plan1::replay::{Install, Replayed, replay_hooked};

pub type Guard = Box<dyn Any>;
pub type Cells = fn(&dyn CompletionPort, &_CompiledRecords, &Address) -> _Compiled<Option<Cell>>;
pub type Comparison = fn(
    &str,
    &str,
    &BoolOrStr,
    &Realization,
    &Realization,
    Option<&str>,
    bool,
    Option<&Cell>,
) -> Resolved;

/// A `project_completed_semantics` replacement.
pub fn semantics<F: Copy + 'static>(name: &'static str, replacement: F) -> Guard {
    Box::new(core_hooks::patch(name, replacement))
}

/// A pietto-emit replacement.
pub fn emission<F: Copy + 'static>(name: &'static str, replacement: F) -> Guard {
    Box::new(emit_hooks::patch(name, replacement))
}

/// The replacements several tests share (the same lambda in each).
fn shared(name: &str) -> Option<Guard> {
    Some(match name {
        // `lambda *args: True`
        "project_completed_semantics._source_argument" => semantics(
            "semantics._source_argument",
            (|_, _, _| Ok(true))
                as fn(&_CompiledRecords, &str, &CompiledScalarFact) -> _Compiled<bool>,
        ),
        // `lambda *args: False`
        "project_completed_semantics._reads_a_parameter" => semantics(
            "semantics._reads_a_parameter",
            (|_, _, _| Ok(false))
                as fn(&_CompiledRecords, Option<&str>, &Address) -> _Compiled<bool>,
        ),
        // `lambda records, address: address`
        "project_completed_semantics._let_value" => semantics(
            "semantics._let_value",
            (|_, address: &Address| Ok(address.clone()))
                as fn(&_CompiledRecords, &Address) -> _Compiled<Address>,
        ),
        // `lambda *a: False`
        "project_completed_semantics._compiled_float_membership" => semantics(
            "semantics._compiled_float_membership",
            (|_, _, _| Ok(false))
                as fn(
                    &_CompiledRecords,
                    &Record,
                    &pietto_semantic::semantic::model::ValueType,
                ) -> _Compiled<bool>,
        ),
        // `admitted(*args, row_option_pair)`: the law with `row_option_pair=False`.
        "project_sql_emission_rows.resolved_membership_realization" => emission(
            "rows.resolved_membership_realization",
            admitted as fn(&str, &str, &BoolOrStr, &[Arc<Realization>], bool) -> Resolved,
        ),
        _ => return None,
    })
}

fn admitted(
    family: &str,
    tag: &str,
    nullable: &BoolOrStr,
    values: &[Arc<Realization>],
    _row_option_pair: bool,
) -> Resolved {
    emit_hooks::original("rows.resolved_membership_realization", || {
        resolved_membership_realization(family, tag, nullable, values, false)
    })
}

/// `lambda *args, operator, rows_both_sides, **_: law(*args, operator=operator,
/// rows_both_sides=False)` (`float_cell` falls in `**_`).
#[allow(clippy::too_many_arguments)]
pub fn rows_apart(
    family: &str,
    tag: &str,
    nullable: &BoolOrStr,
    left: &Realization,
    right: &Realization,
    operator: Option<&str>,
    _rows_both_sides: bool,
    _float_cell: Option<&Cell>,
) -> Resolved {
    emit_hooks::original("rows.resolved_comparison_realization", || {
        resolved_comparison_realization(family, tag, nullable, left, right, operator, false, None)
    })
}

/// The `target` parameter of a case (`'postgres'` or `'mysql'`).
pub fn target(params: &Json) -> String {
    crate::forge_l5fp_plan1::lane::text(crate::forge_l5fp_plan1::lane::get(params, "target"))
        .trim_matches('\'')
        .to_owned()
}

/// Replays `function` with the test's own replacements (`specific`, by patch name and the case's
/// parameters) before the shared ones; every recorded call is replayed, at least one of them under
/// replacements.
pub fn hooked(
    function: &str,
    bundle: Option<crate::forge_l5fp_plan1::replay::Bundle<'_>>,
    specific: &dyn Fn(&Json, &str) -> Option<Guard>,
) -> Replayed {
    let install = |params: &Json, names: &[String]| -> Option<Vec<Guard>> {
        (names.iter())
            .map(|name| specific(params, name).or_else(|| shared(name)))
            .collect()
    };
    let counts = replay_hooked(function, bundle, Some(&install as Install<'_>));
    assert!(
        counts.hooked > 0,
        "{function}: no call replayed under its replacements"
    );
    assert_eq!(
        (counts.patched, counts.bundles, counts.unreplayable),
        (0, 0, 0),
        "{function}: {counts:?}"
    );
    counts
}

/// No replacement of the test's own.
pub fn none(_: &Json, _: &str) -> Option<Guard> {
    None
}
