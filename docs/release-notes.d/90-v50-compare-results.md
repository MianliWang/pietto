### Compare the rows of two results with `pietto import compare-results` (alpha)

[`pietto import compare-results A B`](../import.md#compare-two-results) says whether
two result files hold the same rows, in any order and each as often. Run the original
report and the converted one with your own tools, and give it the two files.

- It reads Arrow IPC and Parquet files, and CSV files whose columns
  `--emission-contract` and `--source` type. It needs no Python package beside Pietto.
- Values compare as in Pietto: None matches None, `1.5` equals `1.50`, `-0.0` equals
  `0.0`, and texts keep letter case. NaN is refused, and so is a Parquet column that
  DuckDB would read as another value, such as a decimal of more than 38 digits, or
  that Parquet holds as a bare integer, such as a duration.
- `--decimal-places NAME=N` rounds a column in both files first, for an average whose
  last places a database chose by its own rule. The output then says "equal after
  rounding".
- It exits with 0 for equal results, 1 for different ones and 2 for a file that it
  cannot compare. It prints counts; `--samples K` adds at most K different rows.
