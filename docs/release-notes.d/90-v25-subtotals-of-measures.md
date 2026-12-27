### Subtotals of measures of several relations

With `group by rollup(lines.l_shipmode)`, an order shipped by two methods
counts once under each method and once in the grand total. The same rule
applies to `cube` and `grouping sets`. Each set computes the
[measures](../language.md#measures-of-several-relations-in-one-query)
over its own rows.

With `group by region, rollup(nation)`, use `total(m, by region)` for
the regional total and `total(m)` for the grand total. If a set leaves
out a key after `by`, PIE-S2908 names the set and the key.

With `group by rollup(k)` and a nullable `k`, selecting `total(count())`
keeps PIE-S2390 for `having k is None` and the warning PIE-S2393 for
selecting `k` without its flag. Use `having k is None and not grouping(k)`
for the group of missing values or `having grouping(k)` for the grand
total. A flag in the same `having` or `qualify` clause also covers a test
such as `same_value(k, 1)` or a replacement such as `coalesce(k, 0)`.

The [checks](../language.md#the-rules-that-a-query-relies-on) include the keys
that each set needs to prove that the measure reads a row once.
