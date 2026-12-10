"""Phase66 Slice14 private emission observation and its real process family."""

from __future__ import annotations

import dataclasses
from types import SimpleNamespace


import _pietto_sql_emission_portable as portable
from pietto._project import project_sql_emission_portable_schema as schema


# -- closed schema, shared constants and the data-only import boundary ------


def test_schema_shared_emission_constants():
    from pietto._project import project_sql_emission_contract as contract
    from pietto._project import project_sql_emission_joins as joining
    from pietto._project import project_sql_emission_parameters as parameters
    from pietto._project import project_sql_emission_results as resulting
    from pietto._project import project_sql_emission_rows as rows
    from pietto._project import project_sql_emission_sets as setting
    from pietto._project import project_sql_emission_windows as windowing

    assert schema.FAMILIES == contract.RELEASES
    assert schema.PHYSICAL == parameters.PHYSICAL
    assert schema.ANCHOR_SUFFIX == {
        physical: parameters.anchor_suffix(physical)
        for physical in parameters.SQL_TYPES
    }
    assert schema.COMPARISON_SPELLING == rows.COMPARISONS
    assert schema.WINDOW_SPELLING == windowing.SPELLING
    assert schema.FRAME_UNITS == windowing.UNIT_SPELLING
    assert schema.FRAME_BOUNDS == windowing.BOUND_SPELLING
    assert schema.FRAME_OFFSETS == windowing.OFFSET_BOUNDS
    assert {
        k.value: (None if v is None else " " + v)
        for k, v in (
            (k, windowing.EXCLUSION_SPELLING.get(k))
            for k in windowing.EXCLUSION_TARGETS
        )
    } == schema.EXCLUSIONS
    assert {k.value: " " + v + " " for k, v in joining.NATIVE_KINDS.items()} == (
        schema.JOIN_SPELLING
    )
    assert set(joining.MEMBERSHIP.values()) == set(schema.MEMBERSHIP_SPELLING)
    assert {
        k.value: v for k, v in setting.KIND_SPELLING.items()
    } == schema.SET_KINDS and {
        k.value: v for k, v in setting.QUANTIFIER_SPELLING.items()
    } == schema.SET_QUANTIFIERS
    assert {k: " " + v for k, v in resulting.DIRECTIONS.items()} == schema.DIRECTIONS
    assert resulting.CARRIERS == schema.CARRIERS
    # The nested association encoders shared by export and correspondence keep
    # every field of their live upstream identity classes.
    from pietto._project import module_attribution as attribution
    from pietto._project.module_bindings import ProjectImportedBindingIdentity
    from pietto._project.module_catalog import ProjectNominalDeclarationIdentity
    from pietto._project.project_sql_plan_source_maps import ProjectSQLSourcePosition

    def field_names(cls):
        return {field.name for field in dataclasses.fields(cls)}

    def namespace(cls, **nested):
        return SimpleNamespace(**{**{n: n for n in field_names(cls)}, **nested})

    nominal = namespace(ProjectNominalDeclarationIdentity)
    # An Unnest locator has no portable form yet (S06): the encoder refuses a
    # present one, so the encoded fields are those of every other occurrence.
    occurrence = namespace(
        attribution.ProjectDeclarationOccurrenceIdentity,
        identity=nominal,
        unnest_position=None,
    )
    imported = namespace(
        attribution.ProjectModuleImportOccurrenceIdentity,
        binding_identity=namespace(ProjectImportedBindingIdentity),
    )
    facade = namespace(attribution.ProjectModuleFacadeOccurrenceIdentity)
    hop = namespace(
        attribution.ProjectModuleAccessHop,
        import_occurrence=imported,
        facade_occurrence=facade,
        target_identity=nominal,
    )
    path = namespace(
        attribution.ProjectModuleOriginPath,
        target_occurrence=occurrence,
        local_occurrence=occurrence,
        import_occurrence=imported,
        hops=(hop,),
    )
    encoded_path = portable._path(path)
    assert encoded_path is not None
    assert set(encoded_path) == field_names(attribution.ProjectModuleOriginPath)
    assert set(encoded_path["target_occurrence"]) == field_names(
        attribution.ProjectDeclarationOccurrenceIdentity
    ) - {"unnest_position"}
    assert set(encoded_path["target_occurrence"]["identity"]) == field_names(
        ProjectNominalDeclarationIdentity
    )
    assert set(encoded_path["import_occurrence"]) == field_names(
        attribution.ProjectModuleImportOccurrenceIdentity
    )
    assert set(encoded_path["import_occurrence"]["binding_identity"]) == field_names(
        ProjectImportedBindingIdentity
    )
    (encoded_hop,) = encoded_path["hops"]
    assert set(encoded_hop) == field_names(attribution.ProjectModuleAccessHop)
    assert set(encoded_hop["facade_occurrence"]) == field_names(
        attribution.ProjectModuleFacadeOccurrenceIdentity
    )
    # The original span/location object is the source of line/column; it is the
    # one position field not transported.
    assert set(portable._location(namespace(ProjectSQLSourcePosition))) == (
        field_names(ProjectSQLSourcePosition) - {"original"}
    )
    for family in schema.FAMILIES:
        for tag, value in (
            ("Bool", True),
            ("Int", -(1 << 63)),
            ("Float", -0.0),
            ("Float", 1e300),
            ("Text", "雪e\u0301😀\"'\\\n"),
        ):
            value_type = SimpleNamespace(
                kind=parameters.ValueTypeKind.KNOWN,
                resolved_type=SimpleNamespace(
                    kind=parameters.TypeKind.BUILTIN, name=tag
                ),
                nullability=parameters.EffectiveNullability.NON_NULL,
            )
            leaf = parameters.SQLLiteral(
                SimpleNamespace(value_type=value_type), None, value
            )
            assert schema.literal_token(tag, value, family) == (
                parameters.literal_token(leaf, family)
            )


# -- complete local coverage over every admitted emission --------------------


# -- values, parameters and UTF-8 ranges ------------------------------------


# -- raw boundary, closed rejections and resources ---------------------------


# -- structural mutations -----------------------------------------------------


# -- runtime refusals, correspondence and refusal to reconstruct -------------


# -- the real process family --------------------------------------------------
