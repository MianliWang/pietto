//! The typed provenance marker on the result keys of the query-block IR's entries, which a
//! rewriter reads (Phase88 88A S2): GROUP BY, DISTINCT and LIMIT 1 keys hold in every state,
//! an authored unique(...) and its images are declared, and a JOIN pairs keys at the weaker.

use pietto_project_core::_project::project_ir_relational_properties::ProjectIRFactProvenance as M;

use crate::forge::{Roots, roots_main};

/// A declared key, its images, the three every-state sources, a DISTINCT over an equal and over
/// a wider key, and JOINs with many or at most one match in either direction.
const SOURCE: &str = "shape Order:
    id: Int
    name: Text
    order_key = unique(id)
source orders: Order = postgres.table(\"orders\")
table by_both:
    from orders
    group by:
        id
        name
    select:
        id
        name
        n = count()
table by_name:
    from orders
    group by:
        name
    select:
        name
        n = count()
table distinct_names:
    from orders
    select distinct:
        name
table first:
    from orders
    select:
        name
        id
    order by:
        id
    limit 1
query result:
    from by_both
    select:
        id
table ids:
    from orders
    select distinct:
        id
table rows:
    from orders
    select distinct:
        id
        name
query pairs:
    from orders
    let g = by_name
    inner join g on orders.id > g.n
    select:
        id = orders.id
        name = g.name
query matched:
    from orders
    let g = by_name
    inner join g on orders.name == g.name
    select:
        id = orders.id
        n = g.n
query reverse:
    from orders
    let g = by_name
    inner join g on orders.id == g.n
    select:
        id = orders.id
        name = g.name
";

/// Each result key of relation `name` as (the field positions of its determinants, its marker).
fn keys(roots: &Roots, name: &str) -> Vec<(Vec<i64>, M)> {
    let entry = roots.entry(name).concrete().expect("a concrete entry");
    (entry.active_properties().relational.keys.iter())
        .map(|key| {
            let positions = (key.determinants.iter())
                .map(|class| class.members[0].field_position)
                .collect();
            (positions, key.provenance)
        })
        .collect()
}

#[test]
fn result_keys_carry_where_they_come_from() {
    let roots = roots_main("provenance", SOURCE);
    assert!(roots.completed.ok, "{:?}", roots.completed.diagnostics);
    let declared = |positions: &[i64]| (positions.to_vec(), M::Declared);
    let every = |positions: &[i64]| (positions.to_vec(), M::EveryState);
    assert_eq!(keys(&roots, "orders"), [declared(&[0])]);
    assert_eq!(keys(&roots, "result"), [declared(&[0])]);
    assert_eq!(keys(&roots, "by_name"), [every(&[0])]);
    assert_eq!(keys(&roots, "distinct_names"), [every(&[0])]);
    assert_eq!(keys(&roots, "first"), [declared(&[1]), every(&[])]);
    // A violated unique(id) repeats id in by_both: its {id} is declared, and the frontier hides
    // the GROUP BY key {id, name} behind it (F1, accepted in v1).
    assert_eq!(keys(&roots, "by_both"), [declared(&[0])]);
    // F2: a DISTINCT lifts an equal declared key; a DISTINCT over more fields does not.
    assert_eq!(keys(&roots, "ids"), [every(&[0])]);
    assert_eq!(keys(&roots, "rows"), [declared(&[0])]);
    // A pair holds where both of its keys hold; a key that a single match keeps is Unknown.
    assert_eq!(keys(&roots, "pairs"), [declared(&[0, 1])]);
    assert_eq!(keys(&roots, "matched"), [(vec![0], M::Unknown)]);
    // A violation of unique(id) can repeat g.name, even though by_name groups on it.
    assert_eq!(keys(&roots, "reverse"), [(vec![1], M::Unknown)]);
}
