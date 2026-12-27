"""compile_checks() and check(): count what violates a project's data rules."""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass
import os

from pietto import _native as _extension
from pietto._native import CompiledChecks
from pietto.compiler import _module_parses
from pietto.execution._access import (
    DuckDBArrowInput,
    DuckDBArrowResources,
    ExecutionLimits,
    MySQLAccess,
    MySQLDeploymentPremise,
    PostgresAccess,
    PostgresDeploymentPremise,
    SQLiteFileInput,
)
from pietto.execution._errors import Failure, RequestRejected, failure
from pietto.execution._query import _native_result

__all__ = ["CheckReport", "CheckResult", "CompiledChecks", "check", "compile_checks"]


@dataclass(frozen=True, slots=True)
class CheckResult:
    """What one data rule gave. ``source`` is the ``(module, name)`` of the
    source the rule is about and ``relation`` its ``(namespace, name)`` in the
    database, or None where a declared check reads a table or a query.
    ``columns`` are the physical names of the field, the key fields, or the
    child fields of a ``references`` check; empty otherwise.

    ``status`` is ``PASSED``, ``FAILED`` or ``UNPROVEN`` and ``violations`` the
    count: rows, or for a ``unique`` rule the key values that more than one row
    has. An ``UNPROVEN`` rule has no count: ``failure`` says why, such as a
    declared fact that the rule relies on and the data breaks. ``samples``
    holds violating rows, at most as many as the call asked for, in no order,
    and ``sample_columns`` names their values; a ``FAILED`` rule whose rows
    could not be read has none, and ``failure`` says why. ``elapsed`` is in
    seconds.
    """

    module: str
    name: str
    kind: str
    source: tuple[str, str]
    relation: tuple[str, str] | None
    columns: tuple[str, ...]
    status: str
    violations: int | None
    elapsed: float
    sample_columns: tuple[str, ...]
    samples: tuple[tuple[object, ...], ...]
    failure: Failure | None


@dataclass(frozen=True, slots=True)
class CheckReport:
    """The results of one check() call, in the order of the compiled rules.

    ``status`` is ``FAILED`` where a rule is, else ``UNPROVEN`` where one is:
    only ``PASSED`` says that every rule holds.
    """

    status: str
    results: tuple[CheckResult, ...]
    route: str
    elapsed: float


def compile_checks(
    project: str | os.PathLike[str],
    *,
    dialect: str,
    emission_contract: str,
    module: str | None = None,
    name: str | None = None,
    constants: Mapping[str, str] | None = None,
) -> CompiledChecks:
    """Compile the data rules of an explicit-module project for ``dialect``.

    The rules are those of ``pietto emit-sql --project --kind check``: every
    rule of the root package, or those of ``module``, which may belong to a
    dependency package, and of these the ones named ``name``, a rule's own
    name: the collation checks that ``--kind check`` prints for the name of a
    table or query run from its SQL only. ``constants`` is compile_query()'s.
    Compiling makes no connection.

    Raises CompileRejected with the failure document of the first rule the
    target refuses, whose kind, name and module start its text, or where no
    rule matches, and RequestRejected (PIE-R1001, PIE-R1002) for an invalid
    argument.
    """
    (checks,) = _native_result(
        _extension.compile_checks(
            project,
            module,
            name,
            dialect,
            emission_contract,
            constants,
            _module_parses(project),
        )
    )
    return checks


def check(
    checks: CompiledChecks,
    *,
    route: str,
    access: PostgresAccess
    | MySQLAccess
    | DuckDBArrowInput
    | tuple[DuckDBArrowInput, ...]
    | SQLiteFileInput,
    premise: PostgresDeploymentPremise | MySQLDeploymentPremise | None,
    limits: ExecutionLimits | None = None,
    samples: int = 0,
    resources: DuckDBArrowResources | None = None,
) -> CheckReport:
    """Count the violations of each rule in one attempt on ``route``.

    ``route``, ``access``, ``premise``, ``limits`` and ``resources`` are as for
    execute(); None for ``limits`` is ``ExecutionLimits()``. The attempt reads
    one snapshot and changes nothing. With ``samples`` above 0, at most
    ``limits.max_rows``, a violated rule's result also holds at most that many
    of its violating rows: their values are your data.

    A violated rule is a result, not an error, and so is a rule that cannot be
    counted: the others are counted as usual. Raises RequestRejected before
    any connection, and AttemptFailed when the attempt ends early; its
    ``failure.rule`` and ``failure.rule_kind`` name the rule that was running.
    """
    if checks is None:
        raise RequestRejected(failure("PIE-R1001", "checks_missing"))
    if type(checks) is not CompiledChecks:
        raise RequestRejected(failure("PIE-R1002", "checks_type_mismatch"))
    if limits is None:
        limits = ExecutionLimits()
    found, route, elapsed = _extension.check(
        checks, route, access, premise, limits, samples, resources
    )
    results = tuple(
        CheckResult(*rule[:6], _status(rule[6]), *rule[6:]) for rule in found
    )
    statuses = {result.status for result in results}
    status = next((s for s in ("FAILED", "UNPROVEN") if s in statuses), "PASSED")
    return CheckReport(status, results, route, elapsed)


def _status(violations: int | None) -> str:
    if violations is None:
        return "UNPROVEN"
    return "FAILED" if violations else "PASSED"
