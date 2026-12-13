### `to_scipy_coo`: sparse arrays beyond 4,096

`pietto.interop.to_scipy_coo(batch, row, column, value, shape)` turns one
open `ResultBatch` into a canonical `scipy.sparse.coo_array` whose shape may
reach 2147483647 (`2**31 - 1`) in each dimension, where `to_scipy_csr` stops
at 4096: coordinates such as user and item ids. It admits what
`to_scipy_csr` admits, three distinct non-nullable fields, `Int` row and
column coordinates and an `Int` or `Float` value, and refuses everything
else in the same order, with the same messages but for its own name and
shape bound. Each record is one entry, in row-major order, with int32
coordinates and the value field's dtype; a repeated coordinate is refused
before SciPy is imported, never summed. The arrays share no memory with the
batch, and `has_canonical_format` is set only after Pietto has checked the
order of the built coordinates. A coordinate that two batches repeat is
summed by SciPy when you add their arrays; grouping the query by both
coordinate fields prevents it
([SciPy](../interop.md#scipy)).
The function needs the `interop-scipy` extra, whose pin is unchanged, and it
is frozen from this release with the rest of `pietto.interop`; the other six
functions are unchanged.

| Entry point | Case | Before | After |
| --- | --- | --- | --- |
| `pietto.interop` | `__all__` and the module's docstring | six functions | seven: `to_scipy_coo` added; a difference from `0.2.3` (RG-P86-1) |
| `pietto.interop.to_scipy_coo` | a batch of admitted fields | `AttributeError` | a canonical `coo_array` |
