//! What Python's tests observe by wrapping a `pietto._project.check` function with `monkeypatch`
//! (feature `forge-counters`, set only from a dependent's `[dev-dependencies]`): thread-local
//! records the ports in `pietto-cli-core` read.

use std::cell::RefCell;
use std::collections::BTreeSet;

use pyvalue::PyStr;

thread_local! {
    /// The `exclude` of each `check_project_parse_only` call an editor pass makes.
    pub static PASSES: RefCell<Vec<BTreeSet<PyStr>>> = const { RefCell::new(Vec::new()) };
    /// The paths of each `_project_editor_facts` result, in its order.
    pub static PROJECTED: RefCell<Vec<Vec<PyStr>>> = const { RefCell::new(Vec::new()) };
}
