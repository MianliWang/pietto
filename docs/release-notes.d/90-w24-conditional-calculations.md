### A conditional protects the calculation it reads

- A row with `quantity` 0 gives 0 in this query. In 0.2.8 DuckDB could
  fail with a division by zero before reaching the conditional.

  ```text
  query rates:
      from lines
      let rate = amount / quantity
      let twice = rate + rate
      select id, charge = 0 if quantity == 0 else twice
  ```

  The SQL can now test which rows need the calculation where it first
  computes it, also for a column of an earlier query read by `from`.
  A test that gives `None` takes the `else` branch. Showing `rate` itself
  as another output still asks for the division on every row.
  See [conditional reads](../language.md#conditional-reads) for the limits.
