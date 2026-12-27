### Sorting products of integer totals on MySQL

In a MySQL single file, `order by k * k * k * k` with `k = sum(x)` in an
earlier table could put different values in the wrong order and change
which row a `limit` kept. MySQL cuts a stored number to 65 digits. The SQL
now checks the value before storage or sorting and raises error 1690 if
it does not fit. A [plain result](../language.md#mysql-file-int-totals) can
still return all its digits. Grouped and window sums of wide integers add
the high and low digits separately so that opposite signs can cancel.
