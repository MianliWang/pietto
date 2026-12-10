//! Project sources of the Python helpers (base tree `c32efdd`), written by
//! `stage2/prep/l5fx-pcore/sources.py`; regenerate rather than edit.

/// `tests/test_ir_project_composition.py`: `_project_files()`.
pub const COMPOSITION_FILES: &[(&str, &str)] = &[
    (
        "a.pietto",
        "from \"b.pietto\" import table Public as Input\nquery final:\n    from consumer\n    select:\n        id\nquery consumer:\n    from Input\n    select:\n        id\nquery second:\n    from Input\n    select:\n        id\n",
    ),
    (
        "b.pietto",
        "from \"c.pietto\" import table projected as Public\nexport table Public\n",
    ),
    (
        "c.pietto",
        "shape Row:\n    id: Int\n    amount: Int\nsource rows: Row = postgres.table(\"rows\")\ntable projected:\n    from rows\n    select:\n        id\n        amount\nexport table projected\n",
    ),
    (
        "d.pietto",
        "shape Other:\n    key: Int\nsource other: Other = postgres.table(\"other\")\nquery other_result:\n    from other\n    select:\n        key\n",
    ),
];
/// `tests/test_ir_project_construction.py`: `_source()`.
pub const CONSTRUCTION_SOURCE: &str = "shape Row:\n    id: Int\n    amount: Int | None\n    category: Text | None\nsource rows: Row = postgres.table(\"rows\")\nquery simple:\n    from rows\n    select:\n        id\n        amount\nquery filtered:\n    from rows\n    where id > 0\n    select:\n        id\n        amount\nquery aggregate_only:\n    from rows\n    select:\n        total = sum(amount)\nquery grouped:\n    from rows\n    group by:\n        category\n    select:\n        category\n        total = sum(amount)\nquery satisfying:\n    from rows\n    group by:\n        category\n    select:\n        category\n        total = sum(amount)\n    having:\n        total > 0\nquery windowed:\n    from rows\n    select:\n        id\n        ranking = row_number() window(order by id)\nquery ordered:\n    from rows\n    select:\n        id\n        amount\n    order by:\n        id desc\nquery limited:\n    from rows\n    select:\n        id\n        amount\n    limit 3\nquery full:\n    from rows\n    let floor = 0\n    let child = window base\n    let base = window(partition by category order by total desc)\n    where id > floor\n    group by:\n        category\n    select:\n        category\n        total = sum(amount)\n        ranking = row_number() window child\n    having:\n        total > 0\n    order by:\n        ranking\n    limit 5\nquery same_a:\n    from rows\n    select:\n        id\nquery same_b:\n    from rows\n    select:\n        id\nquery consumer:\n    from simple\n    select:\n        id\n        amount\nquery broken:\n    from rows\n    select:\n        missing\n";
/// `tests/test_ir_project_evaluation.py`: `_source()`.
pub const EVALUATION_SOURCE: &str = "shape Row:\n    id: Int\n    amount: Int | None\n    category: Text | None\nsource rows: Row = postgres.table(\"rows\")\nquery aggregate_only:\n    from rows\n    select:\n        total = sum(amount)\nquery grouped:\n    from rows\n    group by:\n        category\n    select:\n        category\n        total = sum(amount)\nquery where_group:\n    from rows\n    where id > 0\n    group by:\n        category\n    select:\n        category\n        total = sum(amount)\nquery satisfying:\n    from rows\n    group by:\n        category\n    select:\n        category\n        total = sum(amount)\n    having:\n        total > 0\nquery windowed:\n    from rows\n    select:\n        id\n        ranking = row_number() window(order by id)\n        ranked = rank() window(order by id)\nquery full:\n    from rows\n    let adjusted = amount + id\n    let child = window base\n    let base = window(partition by category order by total desc)\n    where id > 0\n    group by:\n        category\n    select:\n        category\n        total = sum(adjusted)\n        ranking = row_number() window child\n    having:\n        sum(adjusted) > 0\nquery broken:\n    from rows\n    select:\n        missing\n";
/// `tests/test_semantic_grain.py`: `_source()`.
pub const GRAIN_SOURCE: &str = "shape Row:\n    id: Int\n    category: Text | None\n    amount: Int | None\n    id_key = unique(id)\nsource rows_one: Row = postgres.table(\"rows_one\")\nsource rows_two: Row = postgres.table(\"rows_two\")\nshape NoKey:\n    plain: Int | None\nsource unkeyed_rows: NoKey = postgres.table(\"unkeyed\")\nshape Broken:\n    broken: MissingType\nsource broken_rows: Broken = postgres.table(\"broken\")\nquery grouped_one:\n    from rows_one\n    group by:\n        category\n    select:\n        category\n        total = sum(amount)\nquery grouped_two:\n    from rows_one\n    group by:\n        category\n    select:\n        category\n        total = sum(amount)\nquery global_total:\n    from rows_one\n    select:\n        total = sum(amount)\nquery plain_projection:\n    from rows_one\n    select:\n        id\nquery filtered_limited:\n    from rows_one\n    where id > 0\n    select:\n        id\n    order by:\n        id\n    limit 1\nquery broken_group:\n    from rows_one\n    group by:\n        missing\n    select:\n        missing\n";
/// `tests/test_project_parse_only_check.py`: `DEF_HEAD`.
pub const DEF_HEAD: &str = "shape Row:\n    id: Int\n    n: Int | None\n    text: Text\n    row_key = unique(id)\nshape Other:\n    id: Int\n    row_id: Int\nsource rows: Row = postgres.table(\"rows\")\nsource others: Other = postgres.table(\"others\")\ndef idi(x: Int) -> Int: return x\ndef pos(x: Int | None) -> Bool | None: return x > 0\n";
/// `tests/test_project_parse_only_check.py`: `_RECURSION_LIMIT`.
pub const RECURSION_LIMIT: &str =
    "Semantic analysis recursion limit exceeded while processing source.";
