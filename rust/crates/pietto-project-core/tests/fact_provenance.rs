//! The typed provenance marker of output keys and value FDs (Phase88 88A S2, PL.161 P88-2 A):
//! where each builder's key comes from, how a merge and a JOIN combine markers, and that no
//! comparison reads it.

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_project_core::_project::project_completed_semantics::ProjectConcreteCompletedSemanticResult;
use pietto_project_core::_project::project_ir_joins::_image_key;
use pietto_project_core::_project::project_ir_relational_properties::{
    _frontier, _key_fds, ProjectIRFactProvenance as M, ProjectIROutputRelationalProperties,
    ProjectIRSupport, with_at_most_one_row, with_distinct_row_key, with_fixed_classes,
};
use pietto_project_core::py::Witness;

use crate::forge::Project;

/// A declared key and its images, a GROUP BY key and LIMIT 1; `by_both` has an aggregate, since
/// a grouped output needs one.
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
";

fn completed() -> Arc<ProjectConcreteCompletedSemanticResult> {
    Project::new("provenance", &[("main.pietto", SOURCE)])
        .completed()
        .1
}

/// The base relational stage's last output of relation `name`: its result.
fn result_of(
    completed: &ProjectConcreteCompletedSemanticResult,
    name: &str,
) -> Arc<ProjectIROutputRelationalProperties> {
    (completed.verification.root.base_relational.outputs.iter())
        .rfind(|item| {
            let relation = item.output.relation();
            relation.identity.identity.declared_name == name
                && relation.identity.let_position.is_none()
        })
        .cloned()
        .unwrap_or_else(|| panic!("no output of {name}"))
}

/// Each key as (the field positions of its determinants, its marker).
fn keys(properties: &ProjectIROutputRelationalProperties) -> Vec<(Vec<i64>, M)> {
    (properties.keys.iter())
        .map(|key| {
            let positions = (key.determinants.iter())
                .map(|class| class.members[0].field_position)
                .collect();
            (positions, key.provenance)
        })
        .collect()
}

fn support() -> ProjectIRSupport {
    ProjectIRSupport::Opaque(Witness::Unset)
}

/// A support's pointee, the identity a portable plan records.
fn address(support: &ProjectIRSupport) -> usize {
    match support.witness() {
        Witness::Record(record) => Arc::as_ptr(&record).cast::<()>() as usize,
        _ => 0,
    }
}

#[test]
fn each_builder_marks_where_its_key_comes_from() {
    let completed = completed();
    // An authored unique(...) is declared, and so is each image of it.
    assert_eq!(
        keys(&result_of(&completed, "orders")),
        [(vec![0], M::Declared)]
    );
    assert_eq!(
        keys(&result_of(&completed, "result")),
        [(vec![0], M::Declared)]
    );
    // A GROUP BY key holds in every state.
    assert_eq!(
        keys(&result_of(&completed, "by_name")),
        [(vec![0], M::EveryState)]
    );
    // A grouping images the declared key; the frontier hides the GROUP BY key {id, name}
    // behind it (F1, accepted in v1).
    assert_eq!(
        keys(&result_of(&completed, "by_both")),
        [(vec![0], M::Declared)]
    );
    // LIMIT 1 keeps at most one row in every state, beside the declared key.
    assert_eq!(
        keys(&result_of(&completed, "first")),
        [(vec![1], M::Declared), (vec![], M::EveryState)]
    );
}

#[test]
fn merges_take_the_stronger_marker_and_no_comparison_reads_it() {
    let completed = completed();
    let orders = result_of(&completed, "orders");
    let declared = orders.keys[0].clone();
    let mut every = (*declared).clone();
    every.provenance = M::EveryState;
    every.supports.push(support());
    #[allow(clippy::arc_with_non_send_sync)] // the arena-backed records are not `Send`/`Sync`
    let every = Arc::new(every);
    assert!(*declared == *every);
    // Equal keys merge to the stronger marker, in either order: a sound join, not a winner.
    for keys in [
        [declared.clone(), every.clone()],
        [every.clone(), declared.clone()],
    ] {
        let merged = _frontier(&keys);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].provenance, M::EveryState);
    }
    // An FD from a key takes its marker; equal FDs merge to the stronger.
    let (output, classes) = (&orders.output, &orders.value_classes);
    let fds = _key_fds(output, classes, std::slice::from_ref(&declared), Vec::new());
    assert_eq!(fds.len(), 1);
    assert_eq!(fds[0].provenance, M::Declared);
    let mut stronger = (*fds[0]).clone();
    stronger.provenance = M::EveryState;
    assert!(*fds[0] == stronger);
    for keys in [
        [declared.clone(), every.clone()],
        [every.clone(), declared.clone()],
    ] {
        let merged = _key_fds(output, classes, &keys, Vec::new());
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].provenance, M::EveryState);
    }
}

#[test]
fn a_distinct_lifts_only_the_marker_of_its_equal_key() {
    let completed = completed();
    // `result` is one field, so its declared key {id} equals a DISTINCT's row key.
    let result = result_of(&completed, "result");
    let distinct = with_distinct_row_key(&result, support());
    let (old, lifted) = (&result.keys[0], &distinct.keys[0]);
    assert_eq!(distinct.keys.len(), 1);
    assert_eq!(
        (old.provenance, lifted.provenance),
        (M::Declared, M::EveryState)
    );
    // Nothing a plan records moves: the key, its supports, the FDs and the grain.
    assert!(**old == **lifted && old.alternative == lifted.alternative);
    assert_eq!(
        old.supports.iter().map(address).collect::<Vec<_>>(),
        lifted.supports.iter().map(address).collect::<Vec<_>>()
    );
    assert!(
        (distinct.fds.iter().zip(&result.fds)).all(|(new, old)| Arc::ptr_eq(new, old))
            && distinct.fds.len() == result.fds.len()
            && Arc::ptr_eq(&distinct.fd_index, &result.fd_index)
            && Arc::ptr_eq(&distinct.grain, &result.grain)
    );
    // A second DISTINCT lifts nothing.
    assert!(Arc::ptr_eq(
        &with_distinct_row_key(&distinct, support()),
        &distinct
    ));
    // The declared {id} hides the row key of `select distinct: id, name` and stays declared:
    // that DISTINCT says nothing of {id}.
    let orders = result_of(&completed, "orders");
    assert!(Arc::ptr_eq(
        &with_distinct_row_key(&orders, support()),
        &orders
    ));
}

#[test]
fn at_most_one_row_holds_in_every_state_but_a_fixed_declared_key_does_not() {
    let completed = completed();
    let orders = result_of(&completed, "orders");
    let one = keys(&with_at_most_one_row(&orders, support()));
    assert!(one.contains(&(vec![], M::EveryState)) && one.contains(&(vec![0], M::Declared)));
    // `where id == 1` leaves at most one row only where unique(id) holds.
    let fixed = IndexMap::from([(orders.value_classes[0].clone(), true)]);
    let reduced = keys(&with_fixed_classes(&orders, &fixed, support()));
    assert!(reduced.contains(&(vec![], M::Declared)), "{reduced:?}");
}

#[test]
fn a_join_image_keeps_its_marker_unless_a_single_match_keeps_it_alone() {
    let completed = completed();
    let by_name = result_of(&completed, "by_name");
    let classes = &by_name.value_classes;
    let images: IndexMap<_, _> = classes.iter().map(|c| (c.clone(), c.clone())).collect();
    let image = |single| {
        let key = &by_name.keys[0];
        _image_key(
            key,
            &images,
            classes,
            &by_name.output,
            false,
            &support(),
            single,
        )
        .provenance
    };
    assert_eq!((image(false), image(true)), (M::EveryState, M::Unknown));
}

#[test]
fn semi_and_anti_joins_preserve_the_left_key_and_fd_provenance() {
    // The later join makes the existence filter a left-subset stage. Its
    // facts keep the same premises as the original input, with no match bound.
    for (kind, negation) in [("semi", ""), ("anti", "not ")] {
        let main = format!(
            "{SOURCE}query subset:
    from orders
    let g = by_name
    where {negation}any(orders.name == g.name for g in g)
    let next_row = by_name
    inner join next_row on orders.name == next_row.name
    select:
        id = orders.id
"
        );
        let (_, done) = Project::new(kind, &[("main.pietto", &main)]).completed();
        let region = &done.roots.effective_outputs.current_regions[0];
        let [filter, _] = &region.joins[..] else {
            panic!("expected the existence filter and its following JOIN")
        };
        let step = &region.join_properties[0];
        assert!(Arc::ptr_eq(filter, &step.join()));
        let properties = &step.relational;
        assert!(properties.fd_index_deferred());
        assert_eq!(keys(properties), [(vec![0], M::Declared)]);
        assert_eq!(properties.fds.len(), 1);
        assert_eq!(properties.fds[0].provenance, M::Declared);
        let witness = Arc::downgrade(filter);
        drop(done);
        assert!(witness.upgrade().is_none());
    }
}
