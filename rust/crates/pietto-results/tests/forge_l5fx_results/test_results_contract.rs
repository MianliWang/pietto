//! `tests/test_results_contract.py`: the neutral contract and the producer binding over real
//! authored roots, each damaged in one place.

use std::sync::Arc;

use pietto_results::_project::project_arrow_result::{
    _base_charge, _dimensions, _value, BatchLimits, Value,
};
use pietto_results::_project::project_result_binding::{
    Bound, MAX_CHILD_ROWS, Observed, bind_producer, verify_producer_binding,
};
use pietto_results::_project::project_result_contract::{
    PiettoResultContract, Raise, ResultField, ResultShape, Roots, Shape, verify_result_contract,
};

use pietto_qbir::_project::project_query_block_ir::ProjectIRQueryBlockRelationOrdering;

use crate::forge::{
    Fixture, Policy, analysis, big, build_source, decimal, drop_last, int, reversed, s, scalar,
    source, with_entry, with_observation,
};

fn verify(fixture: &Fixture, contract: &PiettoResultContract) -> Result<(), Raise> {
    verify_result_contract(&fixture.ast, contract, &fixture.verification())
}

/// The active ordering of `source(target)` as an ordered, limited query (the plan blocks an
/// ordered owner, so it is read from the analysed IR entry).
fn some_ordering() -> Option<ProjectIRQueryBlockRelationOrdering> {
    let text = source("postgres").replace("table result:", "query result:")
        + "    order by:\n        renamed\n    limit 10\n";
    let (_ast, _completed, bundle, owner) = analysis("contract_ordered", &text);
    let entries = bundle.root().find_owner(&owner);
    let [entry] = entries.as_slice() else {
        panic!("one entry")
    };
    entry
        .concrete()
        .expect("concrete")
        .active_properties()
        .ordering
        .clone()
}

/// tests/test_results_contract.py::test_contract_checks_complete_authority_not_its_own_flag
///
/// `ordinal=True` is forged as the value `1` (an `i64` holds no bool); `shape={}`,
/// `declared=object()` and `canonical=object()` as another leaf's shape, no declaration and
/// another leaf's canonical type; `owner`, `output` and `ordering` as the roots of a foreign or
/// ordered contract. `multiplicity=object()` is type-enforced:
/// `ProjectJoinedRowMultiplicity` has the one member `Bag`.
#[test]
fn test_contract_checks_complete_authority_not_its_own_flag() {
    let built = build_source("contract_damage", "postgres");
    let foreign = build_source("contract_damage_foreign", "mysql");
    let leaves = &built.contract.shape.fields;
    let Shape::Scalar(first_shape) = &leaves[0].shape else {
        panic!("scalar")
    };
    let Shape::Scalar(other_shape) = &leaves[1].shape else {
        panic!("scalar")
    };
    let with_leaf = |leaf: ResultField| -> PiettoResultContract {
        let fields = vec![Arc::new(leaf), leaves[1].clone()];
        graft!(built.contract, shape = Arc::new(ResultShape { fields }))
    };
    let with_leaves = |fields: Vec<Arc<ResultField>>| -> PiettoResultContract {
        graft!(built.contract, shape = Arc::new(ResultShape { fields }))
    };
    let Roots::Project {
        owner,
        output,
        multiplicity,
        ordering,
    } = &built.contract.roots
    else {
        panic!("project roots")
    };
    let Roots::Project {
        owner: foreign_owner,
        output: foreign_output,
        ..
    } = &foreign.contract.roots
    else {
        panic!("project roots")
    };
    let some_ordering = &some_ordering();
    assert!(ordering.is_none() && some_ordering.is_some());
    let roots = |owner: &Arc<_>, output: &_, ordering: &Option<_>| Roots::Project {
        owner: Arc::clone(owner),
        output: Clone::clone(output),
        multiplicity: *multiplicity,
        ordering: Clone::clone(ordering),
    };
    let damaged: Vec<(&str, PiettoResultContract)> = vec![
        ("drop", with_leaves(drop_last(leaves))),
        ("swap", with_leaves(reversed(leaves))),
        (
            "duplicate",
            with_leaves(vec![leaves[0].clone(), leaves[0].clone()]),
        ),
        ("ordinal", with_leaf(graft!(leaves[0], ordinal = 1))),
        (
            "label",
            with_leaf(graft!(leaves[0], label = "other".to_owned())),
        ),
        (
            "shape",
            with_leaf(graft!(leaves[0], shape = leaves[1].shape.clone())),
        ),
        (
            "declared",
            with_leaf(graft!(
                leaves[0],
                shape = Shape::Scalar(graft_arc!(first_shape, declared = None))
            )),
        ),
        (
            "canonical",
            with_leaf(graft!(
                leaves[0],
                shape = Shape::Scalar(graft_arc!(
                    first_shape,
                    canonical = other_shape.canonical.clone()
                ))
            )),
        ),
        (
            "owner",
            graft!(
                built.contract,
                roots = roots(foreign_owner, output, ordering)
            ),
        ),
        (
            "output",
            graft!(
                built.contract,
                roots = roots(owner, foreign_output, ordering)
            ),
        ),
        (
            "ordering",
            graft!(built.contract, roots = roots(owner, output, some_ordering)),
        ),
    ];
    assert!(
        first_shape.declared.is_some(),
        "the declared forge must differ"
    );
    for (damage, bad) in damaged {
        let result = verify(&built, &bad);
        assert!(result.is_err(), "{damage}");
        assert_py_err!(result, ResultError);
    }
    verify(&built, &built.contract).expect("the undamaged contract");
}

/// tests/test_results_contract.py::test_equal_looking_foreign_source_is_not_identity
#[test]
fn test_equal_looking_foreign_source_is_not_identity() {
    let built = build_source("contract_identity", "postgres");
    let other = build_source("contract_identity_other", "postgres");
    assert_py_err!(
        verify_result_contract(&other.ast, &built.contract, &other.verification()),
        ResultError,
        "ROOT"
    );
    let observed: Vec<Observed> = built
        .observations()
        .into_iter()
        .map(Observed::Scalar)
        .collect();
    assert_py_err!(
        bind_producer(&built.contract, &other.artifact, &observed, None, None),
        ResultError,
        "ROOT"
    );
}

/// tests/test_results_contract.py::test_producer_refuses_complete_field_mismatch
///
/// `ordinal=True` is forged as `1`; `upper=2**63` ("width") is type-enforced:
/// `ProducerObservation::upper: Option<i64>`.
#[test]
fn test_producer_refuses_complete_field_mismatch() {
    let built = build_source("producer_damage", "postgres");
    let foreign = build_source("producer_damage_foreign", "mysql");
    let producer = &built.producer;
    type Change = fn(&mut pietto_results::_project::project_result_binding::ProducerObservation);
    let changes: [(&str, Change); 6] = [
        ("family", |o| o.family = "mysql".to_owned()),
        ("storage", |o| o.storage = "pg_int4".to_owned()),
        ("lower", |o| o.lower = Some(-1)),
        ("upper", |o| o.upper = Some(1)),
        ("ordinal", |o| o.ordinal = 1),
        ("label", |o| o.label = "other".to_owned()),
    ];
    let mut damaged: Vec<(&str, _)> = (changes.into_iter())
        .map(|(damage, change)| (damage, with_observation(producer, 0, change)))
        .collect();
    let nullable = with_entry(&producer.fields, 0, |bound| {
        Bound::Field(graft_arc!(scalar(bound), nullable = true))
    });
    damaged.push(("nullability", graft_arc!(producer, fields = nullable)));
    damaged.push((
        "root",
        graft_arc!(producer, artifact = foreign.artifact.clone()),
    ));
    damaged.push((
        "order",
        graft_arc!(producer, fields = reversed(&producer.fields)),
    ));
    damaged.push((
        "drop",
        graft_arc!(producer, fields = drop_last(&producer.fields)),
    ));
    for (damage, bad) in damaged {
        let result = verify_producer_binding(&bad, &built.contract, &built.artifact);
        assert!(result.is_err(), "{damage}");
        assert_py_err!(result, ResultError);
    }
    verify_producer_binding(producer, &built.contract, &built.artifact).expect("undamaged");
}

/// tests/test_results_contract.py::test_protocol_nullability_is_not_logical_authority
#[test]
fn test_protocol_nullability_is_not_logical_authority() {
    let built = build_source("protocol_nullability", "postgres");
    for nullable in [None, Some(false), Some(true)] {
        let mut observed = built.observations();
        for o in &mut observed {
            o.protocol_nullable = nullable;
        }
        let binding = built.bind(&observed).expect("bind");
        let flags: Vec<bool> = binding.fields.iter().map(Bound::nullable).collect();
        assert_eq!(flags, [false, true]);
    }
}

/// tests/test_results_contract.py::test_int_domain_is_exact_without_coercion
#[test]
fn test_int_domain_is_exact_without_coercion() {
    let built = build_source("int_domain", "postgres");
    let leaf = built.field(0).leaf();
    for value in [
        Value::Bool(true),
        Value::Float(1.0),
        decimal(false, "1", 0),
        s("1"),
        big("9223372036854775808"),
        big("-9223372036854775809"),
    ] {
        assert_py_err!(_value(&value, &leaf, false), ResultError, "VALUE_DOMAIN");
    }
    assert!(matches!(_value(&int(1), &leaf, false), Ok(Value::Int(_))));
}

/// tests/test_results_contract.py::test_arrow_absence_is_lazy_and_deterministic
///
/// arrow-rs is linked (no lazy import, so no `ARROW_DEPENDENCY_MISSING`): binding is
/// deterministic, twice to the same schema.
#[test]
fn test_arrow_absence_is_lazy_and_deterministic() {
    let built = build_source("arrow_absence", "postgres");
    let first = Policy::default().bind(&built.producer).expect("bind");
    let second = Policy::default().bind(&built.producer).expect("bind");
    assert_eq!(first.schema, second.schema);
}

/// tests/test_results_contract.py::test_dimensions_refuse_before_allocation
///
/// `BatchLimits(rows=True)` is type-enforced: `BatchLimits::rows: i64`.
#[test]
fn test_dimensions_refuse_before_allocation() {
    let built = build_source("dimensions", "postgres");
    let binding = Policy::default().binding(&built.producer);
    let bytes = |bytes| BatchLimits {
        bytes,
        ..BatchLimits::default()
    };
    for (fields, rows, limits) in [
        (65, 1, BatchLimits::default()),
        (2, 4097, BatchLimits::default()),
        (2, 1, bytes(17)),
    ] {
        let result = _dimensions(fields, rows, &limits)
            .and_then(|()| _base_charge(&binding, rows, &limits).map(drop));
        assert_py_err!(result, ResultError, "LIMIT");
    }
}

/// tests/test_results_contract.py::test_nested_producer_binding_is_private_frozen_and_identity_compared
///
/// Type-enforced: a `ProducerNestedBinding` is shared as `Arc<ProducerNestedBinding>` (no
/// `&mut`: frozen; the crate's `compile_fail` doctest) and has no `PartialEq` (compared by
/// `Arc::ptr_eq`: identity). The constant is checked here.
#[test]
fn test_nested_producer_binding_is_private_frozen_and_identity_compared() {
    assert_eq!(MAX_CHILD_ROWS, 1_048_576);
}
