"""Controlled target inputs and read-only evidence for public R2 recovery.

The caller owns the existing ``Resources`` lifecycle.  This module only reuses
its S06 target fixture setup, constructs public carriers in compiled-source
order, and reads the resulting durable history.  The product still opens the
native owner: source qualification, admissions, Arrow capture and recovery are
never substituted here.
"""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
from typing import Any, cast


@dataclass(frozen=True, slots=True)
class R2Fixture:
    """The four caller-held inputs for one live public R2 query."""

    query: Any
    source_requirements: tuple
    values: tuple
    trust: tuple[str, str, str]
    source: str
    source_order: tuple[tuple[str, str], ...]
    source_occurrences: int
    expected_extent: int


_CROSS_R2 = """query result:
    from rows
    let second = rows
    cross join second
    where rows.id > 0
    select:
        record_id = rows.id
        shifted = second.id + 1
"""


def setup_target(resource) -> tuple[dict[str, Any], ...]:
    """Install the existing immutable retained-source fixture on ``resource``."""
    target = getattr(resource, "target", None)
    if target not in ("postgres", "mysql"):
        raise ValueError("R2_TARGET_RESOURCE")
    from _pietto_execution_source_assurance_probe import manager, setup

    providers = tuple(setup(resource))
    if target == "mysql":
        for table in ("threads", "events_transactions_current"):
            manager(
                resource,
                "GRANT SELECT ON performance_schema."
                + table
                + " TO 'pietto_query'@'%'",
            )
    return providers


def _source_role(target: str) -> str:
    return "pietto_query@%" if target == "mysql" else "pietto_query"


def _cross_extent(relation: str) -> int:
    """The read relation's rows under the first CROSS input's ``id > 0`` filter."""
    from _pietto_execution_source_assurance_cases import (
        R2_BOUND_IDS,
        R2_BOUND_RELATION,
    )

    if relation != R2_BOUND_RELATION:
        raise ValueError("R2_CROSS_FIXTURE_ROWS")
    return sum(identifier > 0 for identifier in R2_BOUND_IDS) * len(R2_BOUND_IDS)


def live_r2(directory, providers, *, target: str = "postgres") -> R2Fixture:
    """Build the live query and its exact public source declarations.

    ``providers`` comes from :func:`setup_target`; names are matched only
    against this query's own sources, in its immutable compiled order.
    """
    from _pietto_sql_emission import CONFIG, source_files
    from _pietto_execution_source_assurance_cases import fixture
    from pietto.execution import R2SourceInput, compile_query

    project = Path(directory) / "public-r2"
    if target not in ("postgres", "mysql"):
        raise ValueError("R2_TARGET")
    item = fixture(target, "R2_bound", "values")
    header, marker, _body = item["source"].partition("query result:\n")
    if marker != "query result:\n":
        raise ValueError("R2_CROSS_SOURCE")
    source_text = header + _CROSS_R2
    project.mkdir(parents=True)
    (project / "pietto.toml").write_text(CONFIG, encoding="utf-8")
    for name, content in sorted(source_files(source_text).items()):
        (project / name).write_text(content, encoding="utf-8")
    (project / "contract.json").write_text(item["contract"], encoding="utf-8")
    query = compile_query(
        project,
        module="main.pietto",
        kind="query",
        name="result",
        dialect=target,
        emission_contract="contract.json",
        literal_policy="bind-safe",
    )
    by_source = {(item["namespace"], item["name"]): item for item in providers}
    template = cast(Any, query)._template
    sources = template.artifact.request.sources
    if len(by_source) != len(providers):
        raise ValueError("FIXTURE_PROVIDER_DUPLICATE")
    source_order = tuple((source.namespace, source.name) for source in sources)
    root_occurrences = source_text.count("\n    from rows\n")
    joined_occurrences = source_text.count(
        "    let second = rows\n    cross join second\n"
    )
    occurrences = root_occurrences + joined_occurrences
    if (
        len(source_order) != 1
        or source_order[0] not in by_source
        or (root_occurrences, joined_occurrences) != (1, 1)
    ):
        raise ValueError("R2_CROSS_SOURCE_ORDER")
    requirements = []
    for source in sources:
        provider = by_source.get((source.namespace, source.name))
        if provider is None:
            raise ValueError("FIXTURE_PROVIDER_SOURCE")
        requirements.append(
            R2SourceInput(
                source.namespace,
                source.name,
                provider["provider"],
                provider["version"],
                provider["revision"],
                provider["namespace"],
                provider["registry"],
                provider["definition"],
                tuple(provider["tokens"]),
                _source_role(target),
                "Owned fixture: immutable token/payload and complete visible "
                "domain; version retained until explicit target cleanup.",
            )
        )
    root = template.artifact.request.verification.completed.root
    values = tuple(slot.original.site.position.literal.value for slot in template.slots)
    if values != (0, 1):
        raise ValueError("R2_CROSS_VALUES")
    extent = _cross_extent(source_order[0][1])
    if extent != 9:
        raise ValueError("R2_CROSS_EXTENT")
    return R2Fixture(
        query,
        tuple(requirements),
        values,
        (
            root.expected_pin,
            root.accepted_producer,
            root.accepted_compatibility[-1],
        ),
        source_text,
        source_order,
        occurrences,
        extent,
    )


def target_inputs(resource):
    """Public per-call access and premise for one already prepared target."""
    target = getattr(resource, "target", None)
    if target == "postgres":
        from pietto.execution import PostgresAccess, PostgresDeploymentPremise

        return (
            PostgresAccess(
                "127.0.0.1",
                resource.port,
                "phase66",
                "pietto_query",
                resource._passwords[1],
                "disable",
            ),
            PostgresDeploymentPremise(("public", "pg_catalog")),
        )
    if target == "mysql":
        from pietto.execution import MySQLAccess, MySQLDeploymentPremise

        return (
            MySQLAccess(
                "localhost",
                resource.port,
                "phase66",
                "pietto_query",
                resource._passwords[1],
                str(resource.ca_path),
                _source_role(target),
            ),
            MySQLDeploymentPremise(("phase66",)),
        )
    raise ValueError("R2_TARGET_RESOURCE")


def prefix_limits():
    """Capture eight data rows after bounded admission metadata."""
    from pietto.execution import ExecutionLimits

    return ExecutionLimits(batch_rows=2, max_rows=8, seconds=60)


def recovery_limits():
    """The fresh recovery attempt has room to enumerate all nine cross rows."""
    from pietto.execution import ExecutionLimits

    return ExecutionLimits(batch_rows=3, max_rows=64, seconds=60)
