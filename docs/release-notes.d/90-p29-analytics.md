### Install the Python analysis libraries together

`pietto[analytics]` selects PyArrow, pandas, Polars, NumPy, SciPy and
Matplotlib at the same versions as `arrow` and the five `interop-*` extras.
The individual extras and the base installation are unchanged. Add
`execute-postgres-adbc` separately for the PostgreSQL ADBC driver.
