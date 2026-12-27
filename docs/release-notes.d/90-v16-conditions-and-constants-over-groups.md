### Outputs over groups take conditions, tests and constants

An output of a query with `group by` or an aggregate is now any expression over
its keys, its aggregates, literals, parameters and numbers that a `let` names, in
single files and projects on every target. A label for the group without a name, a
ratio only where there are enough rows and a flag were a second query before:

```pietto
query nations:
    from sales
    group by nation
    select:
        label = nation if nation is not None else "(no nation)"
        busy = count() > 100
        mean = sum(paid) / count() if count() > 9 else None
        late = 1 if any(s.shipped > s.promised for s in group) else 0
```

`check` answered these outputs with PIE-S2319 or PIE-S2310. A constant also
stands beside the aggregates of all rows, `select level = 2, n = count()`, which
was PIE-S2312. `having`, `order by`, a window and a later query read such an
output like any other. See
[Aggregates and grouping](../language.md#aggregates-and-grouping).

- **`None` beside an aggregate** (`nation = None`) passes `check` in a project
  that reads no JOIN, with the warning PIE-S2385 that a query without groups
  gives, and `emit-sql` refuses it there for want of a type. A single file emits
  it on PostgreSQL and MySQL.
- **A division behind a test of its group** (`100 / size if count() > 9 else None`,
  with `size` a key) is computed only for the groups that pass the test, also in a
  MySQL single file, where MySQL would compute it for every group first and fail for a
  `size` of 0. So is one behind a test of the key in a longer `and` or `or`, as in
  `size != 0 and 100 / size > 3 and count() > 9`. There `coalesce(max(n), 100 / size)`
  has a new SQL text for the same reason.

**Compatibility.** No query is newly refused, and the SQL of a query that
compiled before is unchanged, but for that `coalesce` and for a number `let` or a
calculation of whole numbers that `is None`, `max(a, b)` or `min(a, b)` tests: the SQL
has the one number there, as beside any other operator, and a project no column for
the `let`. Some refusals have another code or text:

- A field outside the aggregates that is no `group by` key is PIE-S2318 at each
  read, in both modes. Inside a larger output it was PIE-S2310 or PIE-S2319.
- An error inside an output, such as an unknown name or a type error, is reported
  alone, without a PIE-S2310 or PIE-S2319 beside it. These two codes now name the
  form that no output over groups takes, such as `any(...)` over a relation, also
  in a project, which gave the bare PIE-S2333 for it.
- A grouped query without any aggregate is PIE-S2320 also where it computes its
  outputs, and a computed output without an alias is PIE-S2304. Both were
  PIE-S2319.
