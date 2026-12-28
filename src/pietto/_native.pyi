# The extension returns tagged tuples. The public Python wrappers unwrap
# these into records or exceptions and supply the defaults for most calls.
import sys
from collections.abc import Callable, Mapping, Sequence
from os import PathLike
from typing import BinaryIO, Literal, Never

from matplotlib.axes import Axes  # pyright: ignore[reportMissingImports]
from matplotlib.collections import PathCollection  # pyright: ignore[reportMissingImports]
from matplotlib.lines import Line2D  # pyright: ignore[reportMissingImports]

from .execution._access import (
    DuckDBArrowInput,
    DuckDBArrowResources,
    ExecutionLimits,
    MySQLAccess,
    MySQLDeploymentPremise,
    PostgresAccess,
    PostgresDeploymentPremise,
    SQLiteFileInput,
)
from .execution._errors import Failure
from .execution._handle import ResultBatch as ResultBatch, ResultHandle as ResultHandle
from .execution._query import CompiledQuery
from .interop import (
    to_numpy as to_numpy,
    to_pandas as to_pandas,
    to_polars as to_polars,
    to_scipy_coo as to_scipy_coo,
    to_scipy_csr as to_scipy_csr,
)

type _Version = tuple[int, int, int]
type _Arg = str | bool | None | list[_Arg] | tuple[_Arg, ...]
type _Diagnostic = tuple[
    str,
    Literal["error", "warning"],
    str,
    str | None,
    int,
    int,
    int | None,
    int | None,
    str | None,
]
type _Reader = Callable[[int, Callable[[], int], Callable[[bytes | None], None]], None]

def argparse_versions() -> list[list[_Version]]: ...
def parse_cli(
    name: str, arguments: Sequence[str], columns: int, known: bool, version: str
) -> (
    tuple[Literal["ns"], list[tuple[str, _Arg]], list[str] | None]
    | tuple[Literal["error"], str, str, str]
    | tuple[Literal["print"], str]
): ...

class _EmissionSession:
    def compile(self, line: bytes) -> bytes | None: ...

def cli_main(
    arguments: Sequence[str], columns: int, version: str | None
) -> tuple[
    int | str | None | _EmissionSession, list[tuple[int, bytes, str | None]]
]: ...
def run_file(
    seam: str,
    path: str,
    option: str,
    output_path: str | None,
    check_mode: str | None,
    settings: Sequence[tuple[str, str]],
) -> tuple[int, bytes, bytes]: ...
def run_path(
    seam: str, path: str, output_format: str, check: bool, write: bool
) -> tuple[int, bytes, bytes]: ...

class _ModuleParses: ...

def run_project_emit_sql(
    arguments: Sequence[str],
    columns: int,
    request: bytes | None = None,
    parses: _ModuleParses | None = None,
) -> tuple[int, bytes, str, bool]: ...
def parse_source(source: str, path: str | None) -> list[_Diagnostic]: ...
def serve_lsp(
    stdout: BinaryIO,
    version: str | None,
    stdin: BinaryIO | None = None,
    reader: _Reader | None = None,
) -> int: ...

# The plotting wrappers make ax keyword-only, but the extension takes it positionally too.
def plot_line(batch: ResultBatch, x: int, y: int, ax: Axes) -> Line2D: ...
def plot_scatter(batch: ResultBatch, x: int, y: int, ax: Axes) -> PathCollection: ...
def _result_batch(batch: object, closed: bool) -> ResultBatch: ...
def _execution_error_codes() -> dict[str, tuple[str, str]]: ...
def _detail_words() -> dict[
    str, tuple[list[str], list[str], list[str], list[str], list[str]]
]: ...
def _execution_failure_text(
    code: str,
    category: str,
    detail: str | None,
    phase: str | None,
    sqlstate: str | None,
    cause: str | None,
    place: tuple[
        tuple[str, str] | None,
        str | None,
        tuple[str, ...] | None,
        int | None,
        str | None,
        str | None,
        str | None,
        str | None,
    ],
    explanation: str | None,
) -> str: ...
def _panic_witness() -> Never: ...
def code_identity() -> str | None: ...
def supported_compatibility() -> tuple[int, int, int, int, str]: ...

type _Request = tuple[Literal["request"], Failure]
type _Values = tuple[object, ...]
type _Parameters = dict[str, object] | None
type _Server = PostgresAccess | MySQLAccess
type _Premise = PostgresDeploymentPremise | MySQLDeploymentPremise

class CompiledTemplate:
    def fields(
        self,
    ) -> tuple[
        str,
        bytes | None,
        bool | None,
        str,
        str,
        str,
        str,
        str,
        str,
        tuple[str, ...],
        tuple[tuple[str, str, bool], ...],
    ]: ...

type _Query = tuple[Literal["ok"], CompiledTemplate] | _Request
type _Compile = tuple[Literal["compile"], str, bytes, str]

def compile_query(
    project: str | PathLike[str],
    module: str,
    kind: str,
    name: str,
    dialect: str,
    emission_contract: str,
    literal_policy: str,
    rewrite_rules: str,
    constants: Mapping[str, str] | None,
    parses: _ModuleParses | None = None,
) -> _Query | _Compile: ...
def export_bundle(
    template: CompiledTemplate,
) -> tuple[Literal["ok"], bytes, str, str, str] | _Request: ...
def load_bundle(
    payload: bytes,
    expected_pin: str,
    accepted_producer: str,
    accepted_compatibility: str,
) -> _Query: ...
def execute(
    query: CompiledQuery,
    route: str,
    access: _Server | DuckDBArrowInput | tuple[DuckDBArrowInput, ...] | SQLiteFileInput,
    premise: _Premise | None,
    limits: ExecutionLimits,
    isolation: str,
    values: _Values | None,
    parameters: _Parameters,
    resources: DuckDBArrowResources | None,
) -> tuple[Literal["ok"], ResultHandle] | _Request: ...

class CompiledChecks:
    @property
    def dialect(self) -> str: ...
    @property
    def rules(self) -> tuple[tuple[str, str, str], ...]: ...

type _Rule = tuple[
    str,
    str,
    str,
    tuple[str, str],
    tuple[str, str] | None,
    tuple[str, ...],
    int | None,
    float,
    tuple[str, ...],
    tuple[tuple[object, ...], ...],
    Failure | None,
]

def compile_checks(
    project: str | PathLike[str],
    module: str | None,
    name: str | None,
    dialect: str,
    emission_contract: str,
    constants: Mapping[str, str] | None,
    parses: _ModuleParses | None = None,
) -> tuple[Literal["ok"], CompiledChecks] | _Request | _Compile: ...
def check(
    rules: CompiledChecks,
    route: str,
    access: _Server | DuckDBArrowInput | tuple[DuckDBArrowInput, ...] | SQLiteFileInput,
    premise: _Premise | None,
    limits: ExecutionLimits,
    samples: int,
    resources: DuckDBArrowResources | None,
) -> tuple[tuple[_Rule, ...], str, float]: ...
def create_reference_sink(
    root: str | PathLike[str],
    namespace: str,
    epoch: int,
    retention_seconds: int,
    budget_bytes: int,
    busy_seconds: float,
) -> tuple[Literal["ok"], str, str, str, int, str, int, float] | _Request: ...

# Only the Unix extension exposes the job store and saved-result readers.
if sys.platform != "win32":
    from .execution._access import R2SourceInput
    from .execution._saved_read import SavedRead as SavedRead
    from .execution._verified_export import VerifiedExport as VerifiedExport
    from .execution._workspace import WorkspaceRef

    class PendingCleanup:
        def close(self) -> None: ...

    class SavedDelivery: ...

    type _Workspace = tuple[Literal["ok"], str, str] | _Request
    type _Operation = tuple[str, str, str, int, str, str]
    type _Ranges = tuple[tuple[int, int], ...]
    type _Generation = tuple[
        str, str, str, str | None, int, _Ranges, _Ranges, int | None, tuple[str, ...]
    ]
    type _Save = (
        tuple[
            Literal["ok"],
            str,
            _Operation | None,
            str | None,
            str | None,
            str | None,
            str | None,
            str | None,
            PendingCleanup | None,
        ]
        | _Request
    )

    def create_workspace(
        root: str | PathLike[str], budget_bytes: int
    ) -> _Workspace: ...
    def open_workspace(
        root: str | PathLike[str], expected_identity: str
    ) -> _Workspace: ...
    def new_operation() -> str: ...
    def new_consumer_identity() -> str: ...
    def operation_result(
        workspace: WorkspaceRef, operation: str
    ) -> tuple[Literal["ok"], _Operation | None] | _Request: ...
    def inspect_job(
        workspace: WorkspaceRef, job: str
    ) -> tuple[Literal["ok"], str, int, tuple[_Generation, ...]] | _Request: ...
    def retire_generation(
        workspace: WorkspaceRef, job: str, generation: str, operation: str
    ) -> tuple[Literal["ok"], *_Operation] | _Request: ...
    def save(
        workspace: WorkspaceRef,
        query: CompiledQuery,
        operation: str,
        route: str,
        access: _Server,
        premise: _Premise,
        limits: ExecutionLimits,
        isolation: str,
        values: _Values | None,
        job: str | None,
        parameters: _Parameters,
    ) -> _Save: ...
    def save_recoverable(
        workspace: WorkspaceRef,
        query: CompiledQuery,
        source_requirements: tuple[R2SourceInput, ...],
        operation: str,
        route: str,
        access: _Server,
        premise: _Premise,
        limits: ExecutionLimits,
        isolation: str,
        values: _Values | None,
        job: str | None,
        parameters: _Parameters,
    ) -> _Save: ...
    def recover(
        workspace: WorkspaceRef,
        job: str,
        generation: str,
        checkpoint: str | None,
        query: CompiledQuery,
        source_requirements: tuple[R2SourceInput, ...],
        operation: str,
        route: str,
        access: _Server,
        premise: _Premise,
        limits: ExecutionLimits,
        expected_pin: str,
        accepted_producer: str,
        accepted_compatibility: str,
        purpose: str,
        seconds: int,
        isolation: str,
        values: _Values | None,
        parameters: _Parameters,
    ) -> _Save: ...
    def relay_live(
        workspace: WorkspaceRef,
        query: CompiledQuery,
        operation: str,
        route: str,
        access: _Server,
        premise: _Premise,
        sink_root: str | PathLike[str],
        expected_sink_identity: str,
        sink_namespace: str,
        sink_epoch: int,
        sink_retention: str,
        sink_budget_bytes: int,
        sink_busy_seconds: float,
        limits: ExecutionLimits | None,
        isolation: str,
        values: _Values | None,
        parameters: _Parameters,
    ) -> _Save: ...
    def open_saved_read(
        workspace: WorkspaceRef,
        job: str,
        generation: str,
        checkpoint: str,
        consumer: str,
        register_operation: str | None,
        open_operation: str,
        expected_pin: str,
        accepted_producer: str,
        accepted_compatibility: str,
        values: _Values,
        scope: str,
        extent: int,
        purpose: str,
        route: str,
        batch_rows: int,
        seconds: int,
        parameters: _Parameters,
    ) -> tuple[Literal["ok"], SavedRead] | _Request: ...
    def release_saved_read(
        workspace: WorkspaceRef,
        job: str,
        generation: str,
        checkpoint: str,
        consumer: str,
        operation: str,
        expected_pin: str,
        accepted_producer: str,
        accepted_compatibility: str,
        values: _Values,
        scope: str,
        extent: int,
        purpose: str,
        route: str,
        batch_rows: int,
        seconds: int,
        parameters: _Parameters,
    ) -> tuple[Literal["ok"], *_Operation] | _Request: ...
    def verified_export(
        workspace: WorkspaceRef,
        job: str,
        generation: str,
        checkpoint: str,
        scope: str,
        extent: int,
        purpose: str,
        route: str,
        values: _Values,
        expected_pin: str,
        accepted_producer: str,
        accepted_compatibility: str,
        seconds: int,
        batch_rows: int,
        parameters: _Parameters,
    ) -> tuple[Literal["ok"], VerifiedExport] | _Request: ...
    def publish_saved_generation(
        workspace: WorkspaceRef,
        job: str,
        generation: str,
        checkpoint: str,
        closing: str,
        purpose: str,
        route: str,
        isolation: str,
        values: _Values,
        expected_pin: str,
        accepted_producer: str,
        accepted_compatibility: str,
        seconds: int,
        operation: str,
        parameters: _Parameters,
    ) -> (
        tuple[
            Literal["ok"],
            str,
            _Operation | None,
            str | None,
            str | None,
            str | None,
            str | None,
            int | None,
            str | None,
            str,
        ]
        | _Request
    ): ...
else:
    # The two job wrappers that read these names directly cannot obtain
    # a callable on Windows. Both attributes are absent from the extension.
    new_operation: Never
    new_consumer_identity: Never
