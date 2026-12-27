### See what a new release changes in your files with `pietto migrate --since`

For a file it can rewrite, `pietto migrate --since 0.2.8 --list FILE` names expressions
that mean something different than in `0.2.8`, with a suggested replacement for each affected sum.
Where Pietto cannot prove that a rewrite preserves the old result, review the expression by hand.

```text
totals.pietto:14:12  sum(fee) is 0 where it was None, over no rows or only None; to keep None: sum(fee) if count(fee) > 0 else None
```

- Each line identifies the affected expression. For sums it gives a replacement. Review the listed
  MySQL enum orderings and UUID comparisons by hand.
- Without `--list` it prints the file with only the affected sums rewritten and sends the list to stderr.
  The input file is untouched. Comments, line endings and all other lines stay.
  For example, it changes `sum(fee) is None` to `count(fee) == 0` and
  keeps comments inside the test. If the rewrite would fail `check`,
  Pietto prints the list, writes no source and exits with 1.
- It finds the changes that [the language page](../language.md#keeping-an-older-meaning) lists, not every change of
  `0.2.9` and of the releases before it, and says so on stderr: these notes have them all.
- `--list` takes several files, or `--project ROOT` for the modules of a project.
  On Windows a module in a subdirectory now keeps its checked types, so a
  grouped sum of a non-null column is no longer flagged for a rewrite.
- A place stands in the list only where rows can change: `coalesce(sum(x), 0)`, `having sum(x) > 100` and
  a `sum` that `count(x) > 0` guards are left alone.
  Migration still checks a window's arguments and keys in later alternatives of
  `coalesce`. A database can compute the window before it chooses a value.
- In a `check` with `group by`, a sum of a non-null field in `ensure` stays as written.
  Where `ensure` needs a rewrite, its aggregates can change the columns of the
  [violating rows](../language.md#the-sql-of-data-rules). Use `select` to choose those columns.
- The file must pass `check`, and the printed one has passed it too.
- `count` takes each argument that `sum` takes, so `count(Float(fee))` works now, on every target that
  writes the `sum`.

[Keeping an older meaning](../language.md#keeping-an-older-meaning) has the changes, one row for
each. `pietto migrate FILE` still modernizes old spelling, as before.
