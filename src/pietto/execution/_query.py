"""compile_query, export_bundle and load_bundle: one explicit-module project
query compiled for execution, its query bundle, and a bundle loaded under the
caller's own trust records."""

from __future__ import annotations

from pietto import _native as _extension
from collections.abc import Mapping
from dataclasses import dataclass
import os
import re
from typing import Any

from pietto.compiler import _module_parses
from pietto.execution._errors import CompileRejected, RequestRejected, failure

__all__ = [
    "CompiledQuery",
    "QueryBundle",
    "compile_query",
    "export_bundle",
    "load_bundle",
]

_CHOICES = {
    "kind": ("table", "query"),
    "dialect": ("postgres", "mysql", "duckdb", "sqlite"),
    "literal_policy": ("preserve", "bind-safe"),
    "rewrite_rules": ("off", "v2"),
}
_RECORD = re.compile("[0-9a-f]{64}")
_KEY = "project.emit.bundle"


class CompiledQuery:
    """A verified query compiled for execution.

    Only compile_query() (``origin`` ``"live"``) and load_bundle() (``origin``
    ``"bundle"``) create one. It holds no access or premise and is never
    executed by inspecting it: repr() and the attributes only read values
    recorded when it was compiled or loaded. It is a snapshot: later edits of
    the project take effect with the next compile_query(). ``slots`` names the
    tag of each value slot, in the order execute(values=...) takes them; slot
    i is ``fixed_values[i]`` of the bind-safe ``emission``, which is the
    ``pietto.sql-emission.v1`` artifact, byte for byte what ``pietto emit-sql
    --project ... --format json`` prints for the same arguments and the
    query's contract (the ``pietto.sql-emission.v2`` artifact for a query
    that declares parameters). ``parameters`` names each declared query
    parameter as ``(name, tag, nullable)``, in declaration order;
    execute(parameters=...) takes their values by name. ``emission`` is None for a loaded bundle,
    which keeps the slot order it was exported with.
    """

    __slots__ = (
        "_template",
        "_origin",
        "_emission",
        "_main_emits",
        "_module",
        "_kind",
        "_name",
        "_dialect",
        "_release",
        "_literal_policy",
        "_slots",
        "_parameters",
    )

    def __init__(self, *arguments, **keywords):
        raise TypeError(
            "CompiledQuery objects are created by compile_query() or load_bundle()"
        )

    def __setattr__(self, name, value):
        raise AttributeError("CompiledQuery is immutable")

    def __delattr__(self, name):
        raise AttributeError("CompiledQuery is immutable")

    def __reduce_ex__(self, protocol):
        raise TypeError(
            "CompiledQuery cannot be pickled or copied; compile again or export"
            " a bundle"
        )

    @property
    def origin(self) -> str:
        return self._origin

    @property
    def module(self) -> str:
        return self._module

    @property
    def kind(self) -> str:
        return self._kind

    @property
    def name(self) -> str:
        return self._name

    @property
    def dialect(self) -> str:
        return self._dialect

    @property
    def release(self) -> str:
        return self._release

    @property
    def literal_policy(self) -> str:
        return self._literal_policy

    @property
    def slots(self) -> tuple[str, ...]:
        return self._slots

    @property
    def parameters(self) -> tuple[tuple[str, str, bool], ...]:
        return self._parameters

    @property
    def emission(self) -> bytes | None:
        return self._emission

    def __repr__(self) -> str:
        return (
            f"CompiledQuery(module={self._module!r}, kind={self._kind!r},"
            f" name={self._name!r}, dialect={self._dialect!r},"
            f" release={self._release!r}, literal_policy={self._literal_policy!r},"
            f" origin={self._origin!r})"
        )


@dataclass(frozen=True, slots=True)
class QueryBundle:
    """A compiled query as bytes, with the three records that name them.

    ``payload`` is the opaque compiled bundle; it holds the query's literal
    values and names, never an access, premise or credential. ``pin`` is the
    content identity of exactly these bytes, ``producer`` the identity of the
    project inputs and code that built them, and ``compatibility`` the
    identity of the Pietto and ANTLR runtime files installed when the query
    was compiled, which the installed code must have to load them. Each is 64
    lowercase hexadecimal characters; none is a signature or a secret, since
    each deterministically identifies the content. Keep the records in your
    own trusted records, apart from the bytes, and pass them to
    load_bundle(). repr() shows the records and the payload's length only.
    """

    payload: bytes
    pin: str
    producer: str
    compatibility: str

    def __repr__(self) -> str:
        return (
            f"QueryBundle(payload=<{len(self.payload)} bytes>, pin={self.pin!r},"
            f" producer={self.producer!r}, compatibility={self.compatibility!r})"
        )


def compile_query(
    project: str | os.PathLike[str],
    *,
    module: str,
    kind: str,
    name: str,
    dialect: str,
    emission_contract: str,
    literal_policy: str = "preserve",
    rewrite_rules: str = "v2",
    constants: Mapping[str, str] | None = None,
) -> CompiledQuery:
    """Compile one ``table`` or ``query`` of an explicit-module project.

    The arguments are those of ``pietto emit-sql --project``: the project
    root, the logical module, the declaration kind and name, the dialect
    (``postgres``, ``mysql``, ``duckdb`` or ``sqlite``), the project-relative emission
    contract, the literal policy (``preserve`` or ``bind-safe``) and the
    rewrite rules (``v2``, or ``off`` for the statement as authored).
    ``constants`` gives top-level constants of the project the values that
    the command's ``--set NAME=VALUE`` gives them, each as that option's text.
    Compiling reads the project files and the installed Pietto code.
    It never connects to a database or reads a schema. The
    whole contract is checked as the command checks it; the query is then
    compiled with its own contract: the canonical JSON of the sources it
    reads, in contract order, and every premise scoped to the statement, to
    one of them or to an expression over one, wherever the contract declares
    it.

    Raises CompileRejected with the same failure document as the command,
    or RequestRejected (PIE-R1001/R1002) for an invalid argument and
    (PIE-R1004/R1005) when a verified artifact cannot become an execution.
    """
    return _native_query(
        _extension.compile_query(
            project,
            module,
            kind,
            name,
            dialect,
            emission_contract,
            literal_policy,
            rewrite_rules,
            constants,
            _module_parses(project),
        )
    )


def _native_result(result) -> list[Any]:
    """The extension's ``("ok", *values)``, or its refusal raised as Python raises it."""
    tag, *values = result
    if tag == "request":
        raise RequestRejected(*values)
    if tag == "compile":
        raise CompileRejected(*values)
    return values


def _native_query(result):
    """The CompiledQuery around a query the extension compiled or loaded."""
    (template,) = _native_result(result)
    query = object.__new__(CompiledQuery)
    for slot, value in zip(
        CompiledQuery.__slots__, (template, *template.fields()), strict=True
    ):
        object.__setattr__(query, slot, value)
    return query


def export_bundle(query: CompiledQuery) -> QueryBundle:
    """Return the query bundle of ``query`` and the three records that name it.

    It works for a compiled and a loaded query alike, reads no file and makes
    no connection. The bundle (``pietto.compiled-execution.v3``) holds what
    the compiler read: the canonical text of the query's module and of every
    module it imports, without comments, the part of the emission contract
    that the query reads, the query's name, the dialect and the literal
    policy. The same inputs, compiled by the same installed code, give the
    same bundle wherever the project directory is. An export compiles the
    bundle again and compares it with the query. Raises RequestRejected for
    a query that is None (PIE-R1001) or not a CompiledQuery (PIE-R1002), for
    a query of a package root (PIE-R1004), and for inputs over the limits of
    the bundle, or of the emission document in the bundle's layout
    (PIE-R1004).
    """
    if query is None:
        raise RequestRejected(failure("PIE-R1001", "query_missing"))
    if type(query) is not CompiledQuery:
        raise RequestRejected(failure("PIE-R1002", "query_type_mismatch"))
    return QueryBundle(*_native_result(_extension.export_bundle(query._template)))


def load_bundle(
    payload: bytes,
    *,
    expected_pin: str,
    accepted_producer: str,
    accepted_compatibility: str,
) -> CompiledQuery:
    """Load exactly the bundle bytes that your own records name.

    The three records have no default and are never taken from the bytes, a
    file beside them or the environment: pass what export_bundle() returned
    when you built the bundle, kept apart from the bytes. Checks run in this
    order and the first failure is raised as RequestRejected: ``payload``,
    ``expected_pin``, ``accepted_producer`` and ``accepted_compatibility``
    are each given (PIE-R1001) and of the right type (PIE-R1002: ``bytes``,
    then 64 lowercase hexadecimal characters); the installed code is the
    code ``accepted_compatibility`` names (PIE-R1005); the bytes are at most
    32 MiB and not empty (PIE-R1002); they are the bytes ``expected_pin``
    names (PIE-R1007); they are a bundle document for the accepted
    compatibility and hold the inputs that ``accepted_producer`` names
    (PIE-R1008). Only then are the inputs compiled: they must compile and be
    exactly what export_bundle() writes for their query (PIE-R1008), which
    becomes an execution template (PIE-R1004). Loading takes about as long as
    compiling, reads no project file, makes no connection and imports no driver.
    """
    return _native_query(
        _extension.load_bundle(
            payload,
            expected_pin,
            accepted_producer,
            accepted_compatibility,
        )
    )
