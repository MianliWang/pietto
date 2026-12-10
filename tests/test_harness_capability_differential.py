from __future__ import annotations

from dataclasses import fields
from pathlib import Path
from typing import Any, cast

import pytest

import pietto._project.capability_pure_boundary as pure_boundary
from _pietto_project_capability import _unknown_inspection
import _pietto_project_capability as slice6
from pietto._project.capability_availability import (
    DeclaredCapabilityProfileAvailabilityReady,
    build_declared_capability_profile_availability,
)
from pietto._project.capability_inspection import (
    _capability_pure_document,
    build_capability_inspection,
)
from pietto._project.capability_matrix import (
    PackageCapabilityCheckingMatrix,
    build_package_capability_checking_matrix,
)
from pietto._project.capability_pure_boundary import (
    CAPABILITY_PURE_ABSENT,
    CapabilityPureOutcome,
    CapabilityPureStatus,
    CapabilityPureTag,
    CapabilityPureValue,
    capability_pure_text,
    encode_capability_pure_value,
    evaluate_capability_document,
)
from pietto._project.model import ProjectRoot
from pietto._project.package_load_plan import LoadedDependencyPackage
from pietto._project.package_loader import LoadedRootPackage
from pietto.semantic.capability_composition import (
    CapabilityProfileCompositionSuccess,
    compose_capability_profiles,
)
from pietto.semantic.capability_facts import (
    CapabilityDisposition,
    CapabilityDispositionKind,
    CapabilityDomain,
    CapabilityKey,
    CapabilityReasonCode,
    CapabilitySupport,
)


@pytest.fixture(scope="module")
def loaded_packages(
    tmp_path_factory: pytest.TempPathFactory,
) -> tuple[LoadedRootPackage, LoadedDependencyPackage]:
    return slice6._loaded_packages(tmp_path_factory.mktemp("slice9-packages"))


def test_portable_carriers_tags_and_outcomes_are_exact() -> None:
    for carrier in (
        pure_boundary.CapabilityPureValue,
        pure_boundary.CapabilityPureField,
        pure_boundary.CapabilityPureRecord,
        pure_boundary.CapabilityPureDocument,
        pure_boundary.CapabilityPureOutcome,
    ):
        assert hasattr(carrier, "__slots__")
    assert tuple(field.name for field in fields(CapabilityPureValue)) == (
        "tag",
        "text",
        "integer",
        "boolean",
    )
    assert tuple(CapabilityPureTag) == (
        CapabilityPureTag.TEXT,
        CapabilityPureTag.ENUMERATION,
        CapabilityPureTag.INTEGER,
        CapabilityPureTag.BOOLEAN,
        CapabilityPureTag.ABSENT,
    )
    assert encode_capability_pure_value(capability_pure_text("")) == "s:"
    assert encode_capability_pure_value(CAPABILITY_PURE_ABSENT) == "n:"
    assert (
        encode_capability_pure_value(capability_pure_text("a\\\tb\nc\rd\x01\x7f雪"))
        == "s:a\\\\\\tb\\nc\\rd\\x01\\x7f雪"
    )
    assert (
        encode_capability_pure_value(
            CapabilityPureValue(tag=CapabilityPureTag.BOOLEAN, boolean=True)
        )
        == "b:true"
    )
    with pytest.raises(TypeError):
        CapabilityPureValue(
            tag=CapabilityPureTag.INTEGER,
            integer=cast(Any, True),
        )
    with pytest.raises(ValueError):
        CapabilityPureOutcome(status=CapabilityPureStatus.OK)
    with pytest.raises(ValueError):
        CapabilityPureOutcome(
            status=CapabilityPureStatus.UNKNOWN_RECORD_KIND,
            canonical_bytes=b"forged\n",
        )


def _assert_zero_delta(matrix: PackageCapabilityCheckingMatrix) -> None:
    fact_set = build_capability_inspection(matrix)
    document = _capability_pure_document(fact_set.inspection)
    outcome = evaluate_capability_document(document)
    assert outcome.status is CapabilityPureStatus.OK
    assert outcome.canonical_bytes == fact_set.canonical_bytes


def test_real_slice1_to_slice8_products_reproduce_exact_bytes(
    loaded_packages: tuple[LoadedRootPackage, LoadedDependencyPackage],
) -> None:
    package, _dependency = loaded_packages
    matrices: list[PackageCapabilityCheckingMatrix] = []

    empty_composition = slice6._composition()
    empty_context = slice6._context(0, empty_composition)
    matrices.append(
        build_package_capability_checking_matrix(package, None, (empty_context,))
    )
    matrices.append(
        build_package_capability_checking_matrix(
            package,
            slice6._binding(package),
            (empty_context,),
        )
    )

    supported_key = slice6._SUPPORTED_PROVIDER_FACT.key
    supported = slice6._target_fact(supported_key)
    unsupported = slice6._target_fact(
        supported_key,
        support=CapabilitySupport.EXPLICITLY_UNSUPPORTED,
    )
    absent_key = CapabilityKey(
        CapabilityDomain.LOGICAL_TYPE,
        subject="FutureScalar",
        operation="catalog_membership",
        context="builtin_registry",
    )
    unknown_key = CapabilityKey(CapabilityDomain.CONVERSION, subject="future")
    checked_cases = (
        (supported_key, slice6._composition(supported)),
        (supported_key, slice6._composition(unsupported)),
        (absent_key, slice6._composition(slice6._target_fact(absent_key))),
        (unknown_key, slice6._composition(slice6._target_fact(unknown_key))),
        (
            slice6._COUNT_CONFLICT_KEY,
            slice6._composition(slice6._target_fact(slice6._COUNT_CONFLICT_KEY)),
        ),
    )
    for key, composition in checked_cases:
        matrices.append(
            build_package_capability_checking_matrix(
                package,
                slice6._binding(package, key),
                (slice6._context(0, composition),),
            )
        )

    blocked_composition = slice6._composition()
    unavailable = build_declared_capability_profile_availability(
        slice6._compiler_ledger()
    )
    assert isinstance(unavailable, DeclaredCapabilityProfileAvailabilityReady)
    matrices.append(
        build_package_capability_checking_matrix(
            package,
            slice6._binding(package, supported_key),
            (slice6._context(0, blocked_composition, unavailable),),
        )
    )
    matrices.append(
        build_package_capability_checking_matrix(
            package,
            slice6._binding(package, supported_key),
            (
                slice6._context(0, slice6._composition(supported)),
                slice6._context(1, slice6._composition()),
            ),
        )
    )

    base = slice6._base(facts=(supported,))
    overlay = slice6._overlay("overlay", base.profile)
    overlay_composition = compose_capability_profiles(base, (overlay,))
    assert isinstance(overlay_composition, CapabilityProfileCompositionSuccess)
    matrices.append(
        build_package_capability_checking_matrix(
            package,
            slice6._binding(package, supported_key),
            (slice6._context(0, overlay_composition),),
        )
    )

    project_base = slice6._base()
    project_composition = compose_capability_profiles(project_base, ())
    assert isinstance(project_composition, CapabilityProfileCompositionSuccess)
    project = ProjectRoot("logical/project")
    project_availability = build_declared_capability_profile_availability(
        slice6._compiler_ledger(),
        slice6._project_ledger(project, project_base),
    )
    assert isinstance(project_availability, DeclaredCapabilityProfileAvailabilityReady)
    matrices.append(
        build_package_capability_checking_matrix(
            package,
            slice6._binding(package),
            (slice6._context(0, project_composition, project_availability),),
        )
    )

    for matrix in matrices:
        _assert_zero_delta(matrix)


def test_relocation_and_hidden_authority_do_not_change_values(tmp_path: Path) -> None:
    first, _ = slice6._loaded_packages(tmp_path / "first")
    second, _ = slice6._loaded_packages(tmp_path / "second")
    first_facts = _unknown_inspection(first)
    second_facts = _unknown_inspection(second)

    assert first is not second
    assert first_facts.inspection == second_facts.inspection
    assert first_facts.canonical_bytes == second_facts.canonical_bytes
    first_outcome = evaluate_capability_document(
        _capability_pure_document(first_facts.inspection)
    )
    second_outcome = evaluate_capability_document(
        _capability_pure_document(second_facts.inspection)
    )
    assert first_outcome.canonical_bytes == second_outcome.canonical_bytes
    for root in (tmp_path / "first", tmp_path / "second"):
        assert str(root).encode() not in cast(bytes, first_outcome.canonical_bytes)


def test_semantic_sensitivity_survives_pure_migration(
    loaded_packages: tuple[LoadedRootPackage, LoadedDependencyPackage],
) -> None:
    package, _dependency = loaded_packages
    baseline = _unknown_inspection(package)
    variants = (
        _unknown_inspection(package, subject="Value"),
        _unknown_inspection(
            package,
            support=CapabilitySupport.EXPLICITLY_UNSUPPORTED,
        ),
        _unknown_inspection(package, source_path="other/path"),
        _unknown_inspection(package, source_reference="other reference"),
        _unknown_inspection(
            package,
            evidence_reason=CapabilityReasonCode.NO_CURRENT_RESULT_RULE,
        ),
        _unknown_inspection(
            package,
            disposition=CapabilityDisposition(
                CapabilityDispositionKind.DEFERRED,
                "Phase 60",
                "later",
            ),
        ),
        _unknown_inspection(package, profile_release="other release"),
        _unknown_inspection(package, project=True),
        _unknown_inspection(package, availability_position_one=True),
    )
    for variant in variants:
        assert variant.canonical_bytes != baseline.canonical_bytes
        outcome = evaluate_capability_document(
            _capability_pure_document(variant.inspection)
        )
        assert outcome.canonical_bytes == variant.canonical_bytes
