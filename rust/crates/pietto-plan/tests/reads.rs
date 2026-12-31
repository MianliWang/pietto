//! `read_values`: the source fields that a statement reads, in any role, and no other. Each
//! case names a result's body and the fields that can change its rows, their order or their
//! values.
#![allow(clippy::arc_with_non_send_sync)] // the plan's records are not `Send`/`Sync`

use std::collections::BTreeSet;
use std::sync::Arc;

use pietto_plan::_project::project_sql_plan_reads::{
    branch_values, branch_values_in_extremes, read_values,
};
use pietto_plan::py::ProjectSQLPlanOrProjectSQLPlanUnavailable as Plan;

use crate::forge;

const HEAD: &str = "shape Row:
    id: Int
    k: Int
    v: Int | None
    w: Int
    note: Text | None
    row_id = unique(id)
    k_key = unique(k)
source t: Row = postgres.table(\"t\")
source u: Row = postgres.table(\"u\")
relationship Link(l: Row, r: Row):
    l.id == r.k
table wide:
    from t
    select:
        id
        k
        v
        w
table numbered:
    from t
    select:
        id
        v
        n = row_number() window(partition by k order by w)
table first:
    from t
    select:
        id
        v
    order by:
        k
    limit 3
table deduplicated:
    from t
    select distinct:
        k
        v
table grouped:
    from t
    group by:
        k
    select:
        k
        total = sum(v)
        top = max(w)
table nested:
    let rows:
        capture u
        from t
        where t.k == u.id
        select:
            id
            v
        order by:
            id
    from u
    select:
        id
        note
        items = collect rows
table heavy:
    from u
    where w > 1
    select:
        id
        k
table checked:
    let top:
        from heavy
        select:
            id
        order by:
            k
        limit 1
    from t
    select:
        id
        m = scalar top.id
        b = k in top
        e = exists top
table flagged:
    from t
    select:
        id
        a = any(b.id == t.v for b in heavy)
";

/// (name, the body of `query result`, the fields it reads).
const CASES: &[(&str, &str, &str)] = &[
    ("a selected field", "from t\nselect:\n    id", "t.id"),
    ("no field", "from t\nselect:\n    n = count()", ""),
    (
        "a let that nobody reads",
        "from t\nlet x = k + w\nselect:\n    id",
        "t.id",
    ),
    (
        "a let",
        "from t\nlet x = k + w\nselect:\n    y = x * 2",
        "t.k t.w",
    ),
    (
        "each operand",
        "from t\nselect:\n    a = k if v is None else id\n    b = coalesce(note, \"\")",
        "t.id t.k t.note t.v",
    ),
    (
        "a filter",
        "from t\nwhere v > 1 and k in (1, 2)\nselect:\n    id",
        "t.id t.k t.v",
    ),
    (
        "a group key that is not selected",
        "from t\ngroup by:\n    k\nselect:\n    n = count()",
        "t.k",
    ),
    (
        "an aggregate's argument, and one that only a having reads",
        "let busy:\n    from t\n    group by:\n        k\n    select:\n        n = sum(v)\n        \
         top = max(w)\n    having top > 1\nfrom busy\nselect:\n    n",
        "t.k t.v t.w",
    ),
    (
        "an aggregate's order",
        "from t\nselect:\n    n = first(v, order by k, id)",
        "t.id t.k t.v",
    ),
    (
        "a sort key that is not selected",
        "from t\nselect:\n    id\norder by:\n    w",
        "t.id t.w",
    ),
    (
        "each column of a distinct",
        "from t\nselect distinct:\n    k\n    v",
        "t.k t.v",
    ),
    (
        "a window's partition and order",
        "from t\nselect:\n    id\n    n = lag(v) window(partition by k order by w)",
        "t.id t.k t.v t.w",
    ),
    (
        "a qualify",
        "from t\nselect:\n    id\nqualify row_number() window(partition by k order by w) == 1",
        "t.id t.k t.w",
    ),
    (
        "both sides of a join",
        "from t\nlet r = u\nleft join r on t.id == r.k\nselect:\n    x = t.v\n    y = r.w",
        "t.id t.v u.k u.w",
    ),
    (
        "a relationship",
        "from t\nlet r = u\ninner join r on Link(t, r)\nselect:\n    x = t.v",
        "t.id t.v u.k",
    ),
    (
        "a cross join of rows only",
        "from t\nlet r = u\ncross join r\nselect:\n    x = t.v",
        "t.v",
    ),
    // A table's own reads count only as far as its reader needs them.
    ("a table's column", "from wide\nselect:\n    v", "t.v"),
    ("a table's rows", "from wide\nselect:\n    n = count()", ""),
    (
        "a table's window that nobody reads",
        "from numbered\nselect:\n    id",
        "t.id",
    ),
    (
        "a table's window",
        "from numbered\nselect:\n    n",
        "t.k t.w",
    ),
    (
        "a table's sort that a limit reads",
        "from first\nselect:\n    id",
        "t.id t.k",
    ),
    (
        "a table's distinct",
        "from deduplicated\nselect:\n    n = count()",
        "t.k t.v",
    ),
    (
        "a table's groups",
        "from grouped\nselect:\n    total",
        "t.k t.v",
    ),
    (
        "the read columns of a union all",
        "let a:\n    from t\n    select:\n        id\n        k\n        v\nlet b:\n    from u\n    \
         select:\n        id\n        w\n        v\nlet both:\n    union all a, b\nfrom both\nselect:\n    k",
        "t.k u.w",
    ),
    (
        "every column of a union distinct",
        "let a:\n    from t\n    select:\n        id\n        k\nlet b:\n    from u\n    \
         select:\n        id\n        w\nlet both:\n    union distinct a, b\nfrom both\nselect:\n    k",
        "t.id t.k u.id u.w",
    ),
    (
        "a captured field and an exists",
        "let some:\n    capture t\n    from u\n    where u.k == t.w\n    select:\n        id\n        v\n\
         from t\nwhere exists some\nselect:\n    id",
        "t.id t.w u.k",
    ),
    (
        "a captured field of a join's later input",
        "let some:\n    capture r\n    from t\n    where t.k == r.w\n    select:\n        id\n\
         from t\nlet r = u\ninner join r on r.id == t.id\nwhere exists some\nselect:\n    y = t.v",
        "t.id t.k t.v u.id u.w",
    ),
    (
        "one column of a scalar read",
        "let top:\n    from u\n    select:\n        a = max(w)\n        b = max(k)\n\
         from t\nselect:\n    id\n    m = scalar top.b",
        "t.id u.k",
    ),
    (
        "a membership read",
        "let ids:\n    from u\n    where w > 1\n    select:\n        k\nfrom t\nwhere v in ids\nselect:\n    id",
        "t.id t.v u.k u.w",
    ),
    (
        "a collected value",
        "from nested\nselect:\n    n = len(nested.items)",
        "t.id t.k t.v u.id",
    ),
    (
        "a collected value that nobody reads",
        "from nested\nselect:\n    note",
        "u.note",
    ),
    // A query that only an expression names is read with it: its rows down to what they are read
    // from, and the values that the expression takes.
    (
        "expression queries that nobody reads",
        "from checked\nselect:\n    id",
        "t.id",
    ),
    (
        "a table's scalar read",
        "from checked\nselect:\n    m",
        "u.id u.k u.w",
    ),
    (
        "a table's membership",
        "from checked\nselect:\n    b",
        "t.k u.id u.k u.w",
    ),
    (
        "a table's exists",
        "from checked\nselect:\n    e",
        "u.k u.w",
    ),
    (
        "an any that nobody reads",
        "from flagged\nselect:\n    id",
        "t.id",
    ),
    (
        "a table's any",
        "from flagged\nselect:\n    a",
        "t.v u.id u.w",
    ),
    (
        "an unnest",
        "from nested\nlet one = unnest(nested.items)\ncross join one\nselect:\n    note",
        "t.id t.k t.v u.id u.note",
    ),
];

#[test]
fn a_statement_reads_the_source_fields_that_its_result_needs() {
    let mut wrong = Vec::new();
    for (name, body, want) in CASES {
        let body: String = body.lines().map(|line| format!("    {line}\n")).collect();
        let roots = forge::roots(
            &format!("reads_{}", name.replace([' ', '\''], "_")),
            &format!("{HEAD}query result:\n{body}"),
        );
        let Ok(Plan::ProjectSQLPlan(plan)) = roots.build(forge::PRESERVE) else {
            wrong.push(format!("{name}: no plan"));
            continue;
        };
        let reads = read_values(&plan);
        let found: BTreeSet<String> = (plan.source_ports.iter())
            .filter(|port| reads.contains(&port.r#ref))
            .map(|port| {
                let source = (plan.sources.iter())
                    .find(|source| Arc::ptr_eq(&source.r#ref, &port.owner))
                    .expect("the port's source");
                let source = &roots.ast.get(source.declaration).name;
                format!("{source}.{}", port.field.evidence.name)
            })
            .collect();
        let found = found.into_iter().collect::<Vec<_>>().join(" ");
        if found != *want {
            wrong.push(format!("{name}: {found}, not {want}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Each let of a body whose value only branches of conditionals read, with how many reads are told
/// apart and the deepest of them.
const BRANCHES: &[(&str, &str, &str)] = &[
    (
        "one read",
        "from t\nlet a = id / w\nselect r = 0 if w == 0 else a",
        "a:1:1",
    ),
    (
        "a chain",
        "from t\nlet a = id / w\nlet b = a + a\nselect r = 0 if w == 0 else b",
        "a:1:1 b:1:1",
    ),
    (
        "two tests",
        "from t\nlet a = id / w\nselect r = 0 if w == 0 else a, s = a if k > 1 else 0",
        "a:2:1",
    ),
    (
        "one test inside another",
        "from t\nlet a = id / w\nselect r = 0 if w == 0 else (a if k > 1 else 0)",
        "a:1:2",
    ),
    (
        "both arms of an inner test",
        "from t\nlet a = id / w\nlet b = a + 1 if k > 1 else a + 2\nselect r = 0 if w == 0 else b",
        "a:1:1 b:1:1",
    ),
    (
        "a read outside",
        "from t\nlet a = id / w\nselect a, r = 0 if w == 0 else a",
        "",
    ),
    (
        "the test itself",
        "from t\nlet a = id / w\nselect r = 0 if a == 0 else id",
        "",
    ),
    (
        "a where",
        "from t\nlet a = id / w\nwhere a > 1\nselect r = 0 if w == 0 else a",
        "",
    ),
    (
        "an order",
        "from t\nlet a = id / w\nselect id, r = 0 if w == 0 else a\norder by a",
        "",
    ),
    (
        "a group",
        "from t\nlet a = id / w\ngroup by a\nselect r = 0 if a == 0 else count()",
        "",
    ),
];

/// The same for a value in a `max(a, b)` or a `min(a, b)`, whose SQL writes each of its values up to
/// four times: what [`branch_values`] tells, and what [`branch_values_in_extremes`] does.
const EXTREMES: &[(&str, &str, [&str; 2])] = &[
    (
        "one bound",
        "from t\nlet a = id / w\nselect r = max(0, a if w != 0 else 0)",
        ["a:4:3", "a:4:1"],
    ),
    (
        "two bounds",
        "from t\nlet a = id / w\nselect r = max(0, min(a if w != 0 else 0, 100))",
        ["a:8:4", "a:8:1"],
    ),
    (
        "four bounds",
        "from t\nlet a = id / w\nselect r = max(1, min(max(2, min(a if w != 0 else 0, 90)), 80))",
        ["", "a:64:1"],
    ),
    (
        "a test outside the bounds",
        "from t\nlet a = id / w\nselect r = 0 if w == 0 else max(0, min(a, 100))",
        ["a:1:1", "a:1:1"],
    ),
    (
        "two bounds of a value that every row reads",
        "from t\nlet a = id / w\nselect r = max(0, min(a, 100))",
        ["", ""],
    ),
    (
        "two bounds beside a read outside",
        "from t\nlet a = id / w\nselect a, r = max(0, min(a if w != 0 else 0, 100))",
        ["", ""],
    ),
];

#[test]
fn a_value_that_only_branches_read_is_told_from_one_that_every_row_reads() {
    let mut wrong = Vec::new();
    let plain = BRANCHES
        .iter()
        .map(|(name, body, want)| (name, body, [*want, ""]));
    let extremes = EXTREMES
        .iter()
        .map(|(name, body, want)| (name, body, *want));
    for (name, body, want) in plain.chain(extremes) {
        let body: String = body.lines().map(|line| format!("    {line}\n")).collect();
        let roots = forge::roots(
            &format!("branches_{}", name.replace(' ', "_")),
            &format!("{HEAD}query result:\n{body}"),
        );
        let Ok(Plan::ProjectSQLPlan(plan)) = roots.build(forge::PRESERVE) else {
            wrong.push(format!("{name}: no plan"));
            continue;
        };
        let found = [
            branch_values(&plan),
            branch_values_in_extremes(&roots.ast, &plan),
        ]
        .map(|branches| {
            let values = plan.let_values.iter().zip(["a", "b"]);
            let found = values.filter_map(|(value, name)| {
                let reads = branches.get(&value.expression)?;
                let deepest = reads.iter().map(Vec::len).max()?;
                Some(format!("{name}:{}:{deepest}", reads.len()))
            });
            found.collect::<Vec<_>>().join(" ")
        });
        if found != want {
            wrong.push(format!("{name}: {found:?}, not {want:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
