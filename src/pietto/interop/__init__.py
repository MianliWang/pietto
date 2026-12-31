"""Interop: one open ResultBatch to one pandas, Polars, NumPy, SciPy or
Matplotlib object.

    from pietto.interop import to_pandas
    frame = to_pandas(batch)

Each function reads the batch once through ``pyarrow.record_batch(batch)``,
never closes it, and returns an object that stays usable after the batch is
closed. Field arguments are field ordinals (an ``int``, never a ``bool``);
labels are never looked up. Errors come in one fixed order: ``TypeError`` for
an argument type (``ax`` is checked only when Matplotlib is installed, so
without it a wrong ``ax`` fails later), ``HandleMisuse`` PIE-R4002 for a
closed batch, ``ValueError``
for an ordinal, field, repeated label, shape, coordinate or value the adapter
does not admit, and ``ModuleNotFoundError`` when the target's extra is not
installed, or, except in ``to_polars``, ``ImportError`` when the process
imported PyArrow before NumPy was installed; the target library's own failures
are not wrapped. After the conversion, the dtypes of a pandas, Polars or NumPy
result, the pandas index and the SciPy type, shape, dtypes, entry count and
order are compared with what docs/interop.md states, and a mismatch is refused
with ``ValueError``; no value, and nothing in a Matplotlib artist, is compared.
A refused call leaves the batch open and draws nothing.

Its contract is frozen from 0.2.3, and to_scipy_coo's from 0.2.7
(docs/interop.md). Importing it loads no PyArrow, no target library and no
``pietto.execution``.
"""

from __future__ import annotations

from typing import TYPE_CHECKING

from pietto import _native

if TYPE_CHECKING:
    import matplotlib.axes  # pyright: ignore[reportMissingImports]
    import matplotlib.collections  # pyright: ignore[reportMissingImports]
    import matplotlib.lines  # pyright: ignore[reportMissingImports]
    import numpy  # pyright: ignore[reportMissingImports]
    import pandas  # pyright: ignore[reportMissingImports]
    import polars  # pyright: ignore[reportMissingImports]
    import scipy.sparse  # pyright: ignore[reportMissingImports]

    from pietto.execution import ResultBatch

__all__ = [
    "plot_line",
    "plot_scatter",
    "to_numpy",
    "to_pandas",
    "to_polars",
    "to_scipy_coo",
    "to_scipy_csr",
]


def to_pandas(batch: ResultBatch) -> pandas.DataFrame:
    """A DataFrame with one column per field, in field order, each of dtype
    ``pandas.ArrowDtype`` of the field's exact Arrow type, a UUID as
    ``fixed_size_binary(16)``, its 16 big-endian bytes, and a RangeIndex.

    Int, Bool, Float, Text, Decimal (decimal128 and decimal256), Date,
    zone-less Timestamp, Instant, Duration and UUID fields are admitted,
    nullable or not, and so is one level of nesting, a list of non-null
    structs of those fields, a nested UUID as 16 bytes too; any other field,
    and a repeated field label, is refused.
    """
    return _native.to_pandas(batch)


def to_polars(batch: ResultBatch) -> polars.DataFrame:
    """A DataFrame with one column per field, in field order, of the Polars
    dtype docs/interop.md maps each admitted Arrow type to.

    Int, Bool, Float, Text, Decimal (decimal128), Date, zone-less Timestamp,
    Instant, Duration and UUID fields are admitted, nullable or not, and so is
    one level of nesting, a list of non-null structs of those fields; a UUID
    becomes its 16 bytes. A decimal256 field, alone or nested, any other field
    and a repeated field label are refused, and any other output dtype than the
    mapped one is refused, never cast.
    """
    return _native.to_polars(batch)


def to_numpy(batch: ResultBatch, column: int) -> numpy.ndarray:
    """An owned, writable copy of one non-nullable Int or Bool field, or one
    Float field with NaN for each null, of shape ``(num_rows,)`` and the
    field's exact width."""
    return _native.to_numpy(batch, column)


def to_scipy_csr(
    batch: ResultBatch,
    row: int,
    column: int,
    value: int,
    shape: tuple[int, int],
) -> scipy.sparse.csr_array:
    """A canonical ``csr_array`` that stores one entry per record, explicit
    zeros included, from three distinct non-nullable fields: Int row and
    column coordinates and an Int or Float value.

    Each dimension of ``shape`` lies between 0 and 4096; a negative,
    out-of-shape or repeated coordinate is refused.
    """
    return _native.to_scipy_csr(batch, row, column, value, shape)


def to_scipy_coo(
    batch: ResultBatch,
    row: int,
    column: int,
    value: int,
    shape: tuple[int, int],
) -> scipy.sparse.coo_array:
    """A canonical ``coo_array`` that stores one entry per record in row-major
    order, explicit zeros included, from three distinct non-nullable fields:
    Int row and column coordinates and an Int or Float value.

    Each dimension of ``shape`` lies between 0 and 2**31 - 1; a negative,
    out-of-shape or repeated coordinate is refused, never summed. The arrays
    share no memory with the batch.
    """
    return _native.to_scipy_coo(batch, row, column, value, shape)


def plot_line(
    batch: ResultBatch, x: int, y: int, *, ax: matplotlib.axes.Axes
) -> matplotlib.lines.Line2D:
    """One Line2D on the caller's Axes, through ``ax.plot``, from two Float
    fields or Int fields whose values lie within ±2**53, nullable or not; a
    null is drawn as NaN."""
    return _native.plot_line(batch, x, y, ax)


def plot_scatter(
    batch: ResultBatch, x: int, y: int, *, ax: matplotlib.axes.Axes
) -> matplotlib.collections.PathCollection:
    """One PathCollection on the caller's Axes, through ``ax.scatter``, from
    the fields plot_line admits."""
    return _native.plot_scatter(batch, x, y, ax)
