//! `tests/test_project_parse_only_check.py`: the project check over the walked script.

use crate::forge_l5fx_pcore::{CONFIG_V2, check, project};
const WALKED: &str = "shape User:\n    id: Int\n    score: Int\n    bonus: Int | None\n\
    source users: User = postgres.table(\"users\")\nshape Order:\n    id: Int\n    user_id: Int\n\
    \x20   amount: Int\nsource orders: Order = postgres.table(\"orders\")\ntable totals:\n\
    \x20   from users\n    inner join orders on users.id == orders.user_id\n\
    \x20   where orders.amount > 0\n    select:\n        uid = users.id\n\
    \x20       amount = orders.amount\nquery result:\n    values(id: Int, label: Text | None):\n\
    \x20       1, \"a\"\n        2, None\n";

/// tests/test_project_parse_only_check.py::test_a_project_check_walks_each_parsed_script_once
///
/// The public half: both projects check OK. The Python test counts `inline_functions._walk` and
/// the admission gate's `fields` calls on the Python route (one walk per script, one more per
/// normalized script); the Rust `_tree_nodes` keeps no per-script walk, so the counts are no
/// Rust property: divergence D-l5fx-pcore-2 (internal, performance; `progress/l5fx-pcore.md`).
#[test]
fn test_a_project_check_walks_each_parsed_script_once() {
    let widened = format!(
        "{WALKED}query widened:\n    from users\n    let s = Float(score)\n    select:\n        id\n\
         \x20       s\n        m = max(score, 3)\n"
    );
    for (name, main) in [("walked", WALKED), ("widened", widened.as_str())] {
        let root = project(
            name,
            &[
                ("pietto.toml", CONFIG_V2.as_bytes()),
                ("main.pietto", main.as_bytes()),
            ],
        );
        assert_eq!(
            check(&root, &[]),
            (
                0,
                "Project check OK: .\nFiles checked: 1\n".to_owned(),
                String::new()
            ),
            "{name}"
        );
    }
}
