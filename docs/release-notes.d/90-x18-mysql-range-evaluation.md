### MySQL respects a failed lower comparison on a column

In files and projects, selecting `1 <= q <= 100 / q` now gives false when
the Int column `q` is zero. Selecting `0 <= q <= 100 / q` still fails.
A division in the lower bound can also fail when the middle column is NULL.

The fix covers repeatable local values, including group results in projects.
A parameter, a subquery or a deeply nested expression in the middle can
still leave MySQL evaluating a bound too early or skipping a required error.
In files this can also happen with aggregate results and Decimal literals
beyond the 30 decimal places of a comparison cast.
