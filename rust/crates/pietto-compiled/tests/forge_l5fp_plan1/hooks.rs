//! The replacements of `test_execution_compiled_families.py`'s monkeypatches (lane l5fp-plan1,
//! iteration 3), by Python patch name (`<module tail>.<name>`, as `record_replay.py` records
//! them), installed through the `forge-hooks` seams of pietto-project-core and pietto-emit for the
//! one recorded call the test made under them (`replay::replay_hooked`).

use std::any::Any;

use pietto_emit::_project::forge_hooks as emit_hooks;
use pietto_emit::_project::project_sql_emission_rows::{Realization, Resolved};
use pietto_emit::py::BoolOrStr;
use pietto_project_base::_project::project_compiled_schema::Address;
use pietto_project_core::_project::forge_hooks as core_hooks;
use pietto_project_core::_project::project_completed_semantics::{
    _Compiled, _CompiledRecords, CompiledScalarFact,
};
use pyvalue::json::Value as Json;

use crate::forge_l5fp_plan1::replay::{Install, Replayed, replay_hooked};

pub type Guard = Box<dyn Any>;
pub type Comparison =
    fn(&str, &str, &BoolOrStr, &Realization, &Realization, Option<&str>) -> Resolved;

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
        _ => return None,
    })
}

/// Replays `function` with the test's own replacements (`specific`, by patch name and the case's
/// parameters) before the shared ones; every recorded call is replayed, at least one of them under
/// replacements.
pub fn hooked(function: &str, specific: &dyn Fn(&Json, &str) -> Option<Guard>) -> Replayed {
    let install = |params: &Json, names: &[String]| -> Option<Vec<Guard>> {
        (names.iter())
            .map(|name| specific(params, name).or_else(|| shared(name)))
            .collect()
    };
    let counts = replay_hooked(function, Some(&install as Install<'_>));
    assert!(
        counts.hooked > 0,
        "{function}: no call replayed under its replacements"
    );
    assert_eq!(
        (counts.patched, counts.unreplayable),
        (0, 0),
        "{function}: {counts:?}"
    );
    counts
}

/// No replacement of the test's own.
pub fn none(_: &Json, _: &str) -> Option<Guard> {
    None
}
