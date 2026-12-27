"""Caller-supplied inputs of one execute() call, and the R2SourceInput of
save_recoverable() and recover(); constructing them does no I/O and reads no
environment. The call checks them, never a constructor."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Literal

__all__ = [
    "DuckDBArrowInput",
    "DuckDBArrowResources",
    "ExecutionLimits",
    "MySQLAccess",
    "MySQLDeploymentPremise",
    "PostgresAccess",
    "PostgresDeploymentPremise",
    "SQLiteFileInput",
]


@dataclass(frozen=True, slots=True, eq=False)
class PostgresAccess:
    """Explicit connection input for one PostgreSQL 18.7 server.

    ``host`` is one TCP host name or IP address: a Unix-socket directory
    (leading ``/``), an abstract socket (leading ``@``) or a host list (a
    comma) is refused. ``sslmode`` is ``require`` (TLS that encrypts but does
    not verify the server's certificate; SCRAM is bound to the TLS channel)
    or ``disable`` (only for the loopback addresses ``127.0.0.1`` and
    ``::1``). ``ca_file`` is None or the path of a PEM file of the CAs you
    trust; with it, ``sslmode`` must be ``require`` and the connection also
    verifies the server's certificate chain against that file and the
    certificate's name against ``host`` (libpq ``verify-full``). The role
    must authenticate with SCRAM-SHA-256. Pietto reads no environment
    variable, service file, password file or certificate in place of these
    fields, and no default or system CA. The password is never shown by
    repr() or str(), and the object refuses pickle and copy.
    """

    host: str
    port: int
    database: str
    user: str
    password: str
    sslmode: str = "require"
    ca_file: str | None = None

    def __repr__(self) -> str:
        # Without a CA the text stays what it was before ca_file existed.
        ca = "" if self.ca_file is None else f", ca_file={self.ca_file!r}"
        return (
            f"PostgresAccess(host={self.host!r}, port={self.port!r},"
            f" database={self.database!r}, user={self.user!r},"
            f" password=<redacted>, sslmode={self.sslmode!r}{ca})"
        )

    def __reduce_ex__(self, protocol):
        raise TypeError(
            "PostgresAccess holds a credential; it cannot be pickled or copied"
        )


@dataclass(frozen=True, slots=True, eq=False)
class PostgresDeploymentPremise:
    """The operator's explicit commitment for one execute() call.

    From before source discovery until the last possible remote use of the
    sources, every administrative path keeps the definitions and security of
    the relations in ``schemas`` stable; row data may change. ``schemas`` is a
    tuple of 1 to 128 distinct schema names that covers the schema of every
    source of the compiled query and includes ``pg_catalog``, where
    qualification checks built-in definitions; other ``pg_*`` schemas and
    ``information_schema`` are refused. Pietto binds the premise to the
    compiled query's own sources and requalifies them on every attempt; it
    does not verify the commitment.

    ``verify`` (keyword-only) says how an attempt verifies, as it opens and
    before any statement or batch, the facts that the shapes declare and the
    query relies on: each field it reads that is never None, each
    ``unique(...)`` key that a proof of the compiler uses, and the contract's
    collation of each Text field that it compares, orders or groups.
    ``"catalog"``, the default, asks the database's catalog and refuses with
    PIE-R2007 what it does not prove (``source_null_unproven``,
    ``source_key_unproven``, ``source_collation_mismatch``). ``"data"`` scans
    the data for the NULLs and duplicates that the catalog leaves
    (``source_null_found``, ``source_key_duplicate``). ``"trust"`` verifies
    nothing. Any other value is PIE-R1002, and save(), save_recoverable(),
    recover() and relay_live() refuse ``"data"`` (PIE-R1002
    ``premise_verify_not_admitted``).

    Managed operator compliance: NOT_INDEPENDENTLY_VERIFIED
    """

    schemas: tuple[str, ...]
    verify: Literal["catalog", "data", "trust"] = field(default="catalog", kw_only=True)

    def __repr__(self) -> str:
        verify = "" if self.verify == "catalog" else f", verify={self.verify!r}"
        return f"{type(self).__qualname__}(schemas={self.schemas!r}{verify})"

    def __reduce_ex__(self, protocol):
        raise TypeError(
            "PostgresDeploymentPremise is a per-call commitment;"
            " it cannot be pickled or copied"
        )


@dataclass(frozen=True, slots=True, eq=False)
class MySQLAccess:
    """Explicit connection input for one MySQL 8.4.13 server.

    ``host`` is one TCP host name or IP address. Unix-socket and host-list
    forms are refused. ``ca_file`` is the explicit trust anchor; Pietto always
    verifies the certificate and its identity. The account and roles are the
    values the freshly qualified context must observe. The password is never
    shown by repr() or str(), and the object refuses pickle and copy.
    """

    host: str
    port: int
    database: str
    user: str
    password: str
    ca_file: str
    account: str
    roles: str = "NONE"

    def __repr__(self) -> str:
        return (
            f"MySQLAccess(host={self.host!r}, port={self.port!r},"
            f" database={self.database!r}, user={self.user!r},"
            f" password=<redacted>, ca_file={self.ca_file!r},"
            f" account={self.account!r}, roles={self.roles!r})"
        )

    def __reduce_ex__(self, protocol):
        raise TypeError(
            "MySQLAccess holds a credential; it cannot be pickled or copied"
        )


@dataclass(frozen=True, slots=True, eq=False)
class MySQLDeploymentPremise:
    """The operator's explicit commitment for one execute() call.

    From before source discovery until the last possible remote use of the
    sources, every administrative path keeps definitions and security in
    ``schemas`` stable; row data may change. Pietto binds the premise to the
    compiled query's own sources and requalifies them on every attempt; it
    does not verify the commitment.

    ``verify`` (keyword-only) says how an attempt verifies, as it opens and
    before any statement or batch, the facts that the shapes declare and the
    query relies on: each field it reads that is never None, each
    ``unique(...)`` key that a proof of the compiler uses, and the contract's
    collation of each Text field that it compares, orders or groups.
    ``"catalog"``, the default, asks the database's catalog and refuses with
    PIE-R2007 what it does not prove (``source_null_unproven``,
    ``source_key_unproven``, ``source_collation_mismatch``). ``"data"`` scans
    the data for the NULLs and duplicates that the catalog leaves
    (``source_null_found``, ``source_key_duplicate``). ``"trust"`` verifies
    nothing. Any other value is PIE-R1002, and save(), save_recoverable(),
    recover() and relay_live() refuse ``"data"`` (PIE-R1002
    ``premise_verify_not_admitted``).

    Managed operator compliance: NOT_INDEPENDENTLY_VERIFIED
    """

    schemas: tuple[str, ...]
    verify: Literal["catalog", "data", "trust"] = field(default="catalog", kw_only=True)

    def __repr__(self) -> str:
        verify = "" if self.verify == "catalog" else f", verify={self.verify!r}"
        return f"{type(self).__qualname__}(schemas={self.schemas!r}{verify})"

    def __reduce_ex__(self, protocol):
        raise TypeError(
            "MySQLDeploymentPremise is a per-call commitment;"
            " it cannot be pickled or copied"
        )


@dataclass(frozen=True, slots=True, eq=False)
class DuckDBArrowInput:
    """One Arrow table of a ``duckdb_arrow`` execute() call, which takes
    one input or a tuple of them, one for each ``relation.name`` it reads.

    ``name`` is the ``duckdb.arrow`` key, which must equal the contract's
    ``relation.name``; ``table`` is a ``pyarrow.Table`` that the caller
    keeps. Constructing it checks nothing, imports nothing and does no I/O:
    execute() checks it and copies the admitted columns before it returns.
    repr() shows the name and the table's type name only, never its
    contents, and the object refuses pickle and copy.
    """

    name: str
    table: Any

    def __repr__(self) -> str:
        return (
            f"DuckDBArrowInput(name={self.name!r}, table=<{type(self.table).__name__}>)"
        )

    def __reduce_ex__(self, protocol):
        raise TypeError(
            "DuckDBArrowInput holds a caller-owned table; it cannot be pickled"
            " or copied"
        )


@dataclass(frozen=True, slots=True, kw_only=True)
class DuckDBArrowResources:
    """What one ``duckdb_arrow`` attempt may use; a field left ``None`` keeps
    its default.

    ``input_bytes`` bounds the Arrow bytes of the columns that the query
    reads, which execute() copies: 1 GiB, at most 16 GiB. ``memory_bytes`` is
    DuckDB's ``memory_limit``, a whole number of GiB: 2 GiB, at most 32 GiB.
    ``threads`` is DuckDB's: 1 for a query with an ``avg`` or a ``Float``
    ``sum``, variance or standard deviation, whose last bits depend on the
    order in which the rows are added, else 4, at most 16. With more, the
    order of rows that no ``order by`` decides, and window values such as
    ``row_number`` over tied rows, change from run to run; with 1 thread two
    runs over the same input give the same rows in the same order. execute()
    checks the values, and ``outcome.resources`` holds what the attempt used.
    """

    input_bytes: int | None = None
    memory_bytes: int | None = None
    threads: int | None = None


@dataclass(frozen=True, slots=True, eq=False)
class SQLiteFileInput:
    """The one SQLite database file of one ``sqlite_file`` execute() call.

    ``path`` is a ``str`` or ``os.PathLike`` naming the caller's file.
    Constructing it checks nothing and does no I/O: execute() checks the
    value, and the attempt opens the file read-only when it opens. The
    object refuses pickle and copy.
    """

    path: Any

    def __reduce_ex__(self, protocol):
        raise TypeError(
            "SQLiteFileInput names a caller-owned file; it cannot be pickled or copied"
        )


@dataclass(frozen=True, slots=True)
class ExecutionLimits:
    """Bounds of one attempt, and the only read limits a caller sets.
    ``batch_rows`` (at most 4096) and ``batch_bytes`` (at most 8 MiB) bound
    each batch; ``max_rows`` and ``max_bytes`` bound what is delivered;
    ``max_bytes`` also counts the route's qualifying profile and catalog
    reads. ``seconds`` is the attempt's deadline. Each PostgreSQL statement is
    also limited to 10 seconds by the server, but for one that returns lists,
    which has the time left of ``seconds``. They bound delivery, not what a
    driver receives: the PostgreSQL rows route receives the whole native
    result at the first batch, so bound the query itself with ``limit``. Only
    a result with lists arrives as its batches are read.
    ``second_run`` is whether a ``mysql_rows`` attempt may run its statement
    once more, with its temporary tables on disk, when the server had no
    memory left for them and no row was handed out; the other routes have no
    such run."""

    batch_rows: int = 256
    batch_bytes: int = 1024 * 1024
    max_rows: int = 1048576
    max_bytes: int = 64 * 1024 * 1024
    seconds: float = 20.0
    second_run: bool = True


@dataclass(frozen=True, slots=True)
class R2SourceInput:
    """One caller declaration. It grants no authority until native admission."""

    namespace: str
    name: str
    provider: str
    version: str
    revision: str
    registry_namespace: str
    registry_name: str
    definition: str = field(repr=False)
    token_columns: tuple[str, ...]
    role: str
    provider_guarantee: str


# Its public owner (the alpha's saved-result names).
R2SourceInput.__module__ = "pietto.execution._r2"
