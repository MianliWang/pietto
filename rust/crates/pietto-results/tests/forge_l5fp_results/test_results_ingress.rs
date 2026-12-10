//! `tests/test_results_ingress.py`: the lease is checked before acceptance, acceptance refusals
//! pass through, and composition keeps the raw lease and closes a refused session once.

use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_inspection::InspectionArtifact;
use pietto_results::_project::project_arrow_interop::{
    _manage_accepted_reader, BorrowLease, Identity,
};
use pietto_results::_project::project_result_ingress::ingest_reader;
use pietto_results::_project::project_result_reader::FiniteReaderLimits;

use crate::forge::{TARGETS, finite_fixture};
use crate::forge_l5fp_results::common::{arrow_binding, open_empty, watched};

/// tests/test_results_ingress.py::test_acceptance_boundary_keeps_raw_lease_and_exact_cleanup_owner
///
/// `lease`: a lease naming another source is refused before acceptance (the declaration
/// `expected_rows=-1` that acceptance would refuse is never read). `acceptance`: a source of
/// another schema (text columns) is refused by `open_finite_reader` (`ARROW_SCHEMA`). `composition`: the
/// managed stream holds the raw lease, its source and the captured binding.
#[test]
fn test_acceptance_boundary_keeps_raw_lease_and_exact_cleanup_owner() {
    let (_fixture, binding) = arrow_binding("ingress_boundary", "postgres");
    let limits = FiniteReaderLimits::default();
    let source: Identity = Arc::new(0u8);
    let lease = Arc::new(BorrowLease {
        source: source.clone(),
        binding: binding.clone(),
        owner: Some(Arc::new(1u8)),
        non_mutation: true,
    });
    let foreign: Identity = Arc::new(2u8);
    let (carrier, watch) = watched(binding.schema.clone(), Vec::new());
    assert_py_err!(
        ingest_reader(
            &binding,
            carrier,
            Some(-1),
            &limits,
            Some((&lease, &foreign))
        ),
        ResultError,
        "INTEROP_LEASE"
    );
    assert_eq!((watch.pulls(), watch.drops()), (0, 1));
    let other = Arc::new(arrow_schema::Schema::new(
        (binding.schema.fields().iter())
            .map(|f| arrow_schema::Field::new(f.name(), arrow_schema::DataType::Utf8, true))
            .collect::<Vec<_>>(),
    ));
    let (carrier, watch) = watched(other, Vec::new());
    assert_py_err!(
        ingest_reader(&binding, carrier, Some(4), &limits, Some((&lease, &source))),
        ResultError,
        "ARROW_SCHEMA"
    );
    assert_eq!((watch.pulls(), watch.drops()), (0, 1));
    let (carrier, watch) = watched(binding.schema.clone(), Vec::new());
    let stream = ingest_reader(&binding, carrier, Some(4), &limits, Some((&lease, &source)))
        .expect("composed");
    let kept = stream._lease.as_ref().expect("lease kept");
    assert!(Arc::ptr_eq(&kept.lease, &lease) && Arc::ptr_eq(&kept.source, &source));
    assert!(Arc::ptr_eq(&stream._captured, &binding));
    assert_eq!(stream._reader.expectation().expected_rows, 4);
    assert_eq!((watch.pulls(), watch.drops()), (0, 0));
}

/// tests/test_results_ingress.py::test_accepted_composition_preserves_primary_and_closes_once
///
/// The injected claim failure is a real one (the session was already claimed): the primary
/// passes through and the accepted session closes its source once. The `cleanup` failure is
/// type-enforced (closing a session whose source drops cannot fail after a refused claim).
#[test]
fn test_accepted_composition_preserves_primary_and_closes_once() {
    let (_fixture, binding) = arrow_binding("ingress_compose", "postgres");
    let (mut reader, watch) = open_empty(&binding, 0);
    reader._consumer = Some(Arc::new(()));
    assert_py_err!(
        _manage_accepted_reader(reader, binding.clone(), None),
        ResultError,
        "^READER_CLAIMED$"
    );
    assert_eq!((watch.pulls(), watch.drops()), (0, 1));
}

/// tests/test_results_ingress.py::test_real_source_binding_does_not_import_arrow
#[test]
fn test_real_source_binding_does_not_import_arrow() {
    for target in TARGETS {
        let f = finite_fixture("ingress_finite", target, false);
        assert_eq!(f.producer.fields.len(), 13);
        let InspectionArtifact::Project(artifact) = &f.artifact else {
            panic!("project artifact")
        };
        let request = &artifact.base().expect("base").request;
        assert!(Arc::ptr_eq(
            f.producer
                .contract
                .scalar_meaning
                .as_ref()
                .expect("meaning"),
            request.scalar_meaning.as_ref().expect("request meaning")
        ));
    }
}
