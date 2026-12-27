"""Public-entry matrix of collection-carrying queries; importing acquires nothing.

- The closed classes of the ``pietto.execution`` entries by the shape they carry.
- The hand-written expected cell of each (dialect, entry, route, origin): an
  admission (A), a permanent refusal (P) or a transitional refusal (T) that
  either keeps its word or, once admitted, stops where its flat control stops.
- ``Witness``: one test function's loopback listener that every access points
  at, and counting observers of the workspace opener and the sink resolver
  that forward to the originals. ``drive`` calls one public entry twice;
  ``settle`` waits one bounded window for any connection the cells made.
- ``seam``: the one replaced name, the collection predicate of every gate.
- ``laws``: the matrix laws L1-L8 over driven facts.
- ``operations``: the collection operations of a compiled query's own records.

No driver, pyarrow or database is loaded or reached.
"""

from __future__ import annotations

from collections.abc import Iterable
from dataclasses import dataclass
import inspect
import re
from typing import Any


ENTRIES = ("execute", "save", "save_recoverable", "recover", "relay_live")
FLAT: frozenset[str] = frozenset()
CLOSURES = (
    frozenset({"collect"}),
    frozenset({"unnest"}),
    frozenset({"collect", "unnest"}),
)

# Every public entry carries a query, a saved job, produces a query or carries
# no shape; types are values, not entries.
QUERY = frozenset(
    {"execute", "export_bundle", "save", "save_recoverable", "recover", "relay_live"}
)
SAVED = frozenset(
    {
        "open_saved_read",
        "release_saved_read",
        "verified_export",
        "publish_saved_generation",
        "retire_generation",
        "inspect_job",
    }
)
PRODUCER = frozenset({"compile_query", "load_bundle"})
NO_SHAPE = frozenset(
    {
        # A rule selects no collection, and its rows are flat.
        "check",
        "compile_checks",
        "create_reference_sink",
        "create_workspace",
        "open_workspace",
        "new_operation",
        "new_consumer_identity",
        "operation_result",
    }
)

DRIVERS = ("adbc_driver", "psycopg", "pyarrow", "mysql")
COLLECTION_WORDS = frozenset(
    {
        "collection_route_not_admitted",
        "collection_child_not_admitted",
        "relay_collection_not_admitted",
        "collection_limit_exceeded",
        "recovery_collection_not_admitted",
    }
)

ADMIT = ("A", "ADMIT", "ResultHandle")
ROUTE = ("P", "PIE-R1003", "collection_route_not_admitted")
UNAVAILABLE = ("P", "PIE-R1003", "route_dialect_mismatch")
T_FOLLOWS = ("T", "PIE-R1009", "internal_workspace_object")
P_ENTRY = ("P", "PIE-R1004", "relay_collection_not_admitted")


def _expected() -> dict[tuple[str, str, str, str], tuple[str, str, str]]:
    """Each (dialect, entry, route, origin) cell of a collection-carrying query."""
    cells = {}
    for origin in ("live", "bundle"):
        r2 = (
            "recovery_collection_not_admitted"
            if origin == "live"
            else "internal_recovery_live_query"
        )
        for entry in ENTRIES:
            cells["postgres", entry, "postgres_adbc", origin] = ROUTE
            cells["postgres", entry, "mysql_rows", origin] = UNAVAILABLE
            cells["mysql", entry, "mysql_rows", origin] = ROUTE
            cells["mysql", entry, "postgres_rows", origin] = UNAVAILABLE
            cells["mysql", entry, "postgres_adbc", origin] = UNAVAILABLE
        cells["postgres", "execute", "postgres_rows", origin] = ADMIT
        cells["postgres", "save", "postgres_rows", origin] = T_FOLLOWS
        cells["postgres", "relay_live", "postgres_rows", origin] = P_ENTRY
        for entry in ("save_recoverable", "recover"):
            cells["postgres", entry, "postgres_rows", origin] = ("P", "PIE-R1004", r2)
    return cells


EXPECTED = _expected()


@dataclass(frozen=True)
class Fact:
    """One driven cell: its word, its second run and its effects; a flag is
    set when either run set it."""

    subject: str
    dialect: str
    origin: str
    entry: str
    route: str
    closure: frozenset[str]
    code: str
    detail: str | None
    again: tuple[Any, ...]
    chained: bool = False
    leaked: bool = False
    connects: int = 0
    workspaces: int = 0
    sinks: int = 0
    files: bool = False
    threads: bool = False
    shared_connects: int = 0
    drivers: tuple[str, ...] = ()  # informative: a worker may hold them already
    leaf: str | None = None

    @property
    def key(self) -> tuple[str, str, str, str, str]:
        return (self.subject, self.dialect, self.origin, self.entry, self.route)

    @property
    def word(self) -> tuple[str, str | None]:
        return (self.code, self.detail)

    @property
    def refused(self) -> bool:
        return self.code != "ADMIT"

    @property
    def effects(self) -> tuple[Any, ...]:
        return (self.connects, self.workspaces, self.sinks, self.files, self.threads)


def unclassified(module: Any) -> tuple[str, ...]:
    """Entries of ``module.__all__`` outside exactly one class or in a class
    their parameters contradict, and class names the module lacks."""
    classes = (QUERY, SAVED, PRODUCER, NO_SHAPE)
    wrong = set(frozenset().union(*classes) - set(module.__all__))
    for name in module.__all__:
        value = getattr(module, name)
        if isinstance(value, type):
            continue
        parameters = inspect.signature(value).parameters
        homes = [c for c in classes if name in c]
        if (
            len(homes) != 1
            or (name in QUERY) != ("query" in parameters)
            or (name in SAVED) != ("job" in parameters and "query" not in parameters)
        ):
            wrong.add(name)
    return tuple(sorted(wrong))


def _rank(word: tuple[str, str | None]) -> float:
    """The position of a refusal word in the documented precedence."""
    code, detail = word
    if detail == "premise_scope_mismatch":
        return 4
    if code in ("PIE-R1001", "PIE-R1002") or detail == "route_dialect_mismatch":
        return 1
    order = {
        "fresh_profile_missing": 2,
        "internal_compiled_binding_required": 2,
        "collection_route_not_admitted": 3,
        "collection_child_not_admitted": 6,
        "internal_recovery_live_query": 7.0,
        "recovery_collection_not_admitted": 7.1,
        "relay_collection_not_admitted": 8,
    }
    if detail in order:
        return order[detail]
    if detail is not None and detail.startswith(("recovery_", "internal_recovery_")):
        return 7.2
    return 5  # the execution target and result contract checks


def _applicable(fact: Fact, control: Fact | None) -> set[tuple[str, str | None]]:
    """The refusals that apply to a collection-carrying cell at once."""
    words = set()
    if control is not None and control.refused and not any(control.effects):
        words.add(control.word)
    if fact.route != "postgres_rows":
        words.add(("PIE-R1003", "collection_route_not_admitted"))
    if fact.entry in ("save_recoverable", "recover"):
        words.add(("PIE-R1004", "recovery_collection_not_admitted"))
    if fact.entry == "relay_live":
        words.add(("PIE-R1004", "relay_collection_not_admitted"))
    return words


def _follows(fact: Fact, control: Fact | None) -> bool:
    """An admitted transitional cell stops where its flat control stops, with
    its word; any other word, a workspace word included, is a third outcome."""
    return (
        control is not None
        and (fact.word, fact.effects) == (control.word, control.effects)
        and fact.code != "PIE-R1999"
        and not fact.code.startswith("RAISED:")
    )


def laws(facts: Iterable[Fact], expected=EXPECTED) -> tuple[str, ...]:
    """The ids of the matrix laws the facts break; empty when all hold. A
    fact with an empty closure is the flat control of its cell."""
    facts = tuple(facts)
    controls = {f.key: f for f in facts if not f.closure}
    broken = set()
    for f in facts:
        if f.again != (f.code, f.detail, f.workspaces, f.sinks) or (
            f.refused
            and (
                f.chained
                or f.leaked
                or not re.fullmatch(r"[a-z][a-z0-9_]*", f.detail or "none")
            )
        ):
            broken.add("L6")
        if not f.closure:
            continue
        cell = expected.get((f.dialect, f.entry, f.route, f.origin))
        kind = cell[0] if cell else None
        control = controls.get(f.key)
        follows = kind == "T" and _follows(f, control)
        if f.refused and (f.shared_connects or (not follows and any(f.effects))):
            broken.add("L1")
        if control is not None and kind != "A" and not follows:
            words: set[str | None] = set(COLLECTION_WORDS)
            if control.refused and not any(control.effects):
                words.add(control.detail)
            if not f.refused or any(f.effects) or f.detail not in words:
                broken.add("L2")
        if kind == "P" and f.word != cell[1:]:
            broken.add("L4")
        if kind == "T" and not follows:
            broken.add("L5")
        applicable = _applicable(f, control)
        if len(applicable) > 1 and f.word != min(applicable, key=_rank):
            broken.add("L7")
    nested_facts = [f for f in facts if f.closure]
    closures: dict[Any, set[Any]] = {}
    leaves: dict[Any, dict[Any, set[Any]]] = {}
    for f in nested_facts:
        if f.detail != "collection_child_not_admitted":
            closures.setdefault((f.key, f.leaf), set()).add(f.word)
        if f.leaf is not None and f.detail != "collection_child_not_admitted":
            group = leaves.setdefault(f.key[1:] + (f.closure,), {})
            group.setdefault(f.leaf, set()).add(f.word)
    if any(len(words) > 1 for words in closures.values()):
        broken.add("L3")
    for group in leaves.values():
        if len(group) > 1 and len(set().union(*group.values())) > 1:
            broken.add("L8")
    return tuple(sorted(broken))
