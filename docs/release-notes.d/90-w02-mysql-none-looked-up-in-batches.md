### Pair no row without a value where MySQL looks rows up in batches

**Emit such SQL again if your sessions turn `batched_key_access` on.** It is off by default. With
`optimizer_switch='mrr_cost_based=off,batched_key_access=on'` MySQL 8.4.12 and 8.4.13 return wrong rows, without an
error, for a condition that holds an equality with a column or a test of that column for None, where the table declares
the column NOT NULL and has an index on it:

```text
left join o on (o.code == rows.code or o.code is None) and o.g > 0
```

A row whose `code` is None got a partner in place of None, and `not any(...)` with such a condition lost the row. Release
`0.2.8` writes such statements, from projects and from single files, for every type.

Such a statement now has `batched_key_access=off` in its hint. The rule is broader than the fault: it covers each
statement whose conditions on some relation hold a comparison with another relation, an `or` and a test for None. The rows
and the plans at MySQL's default settings stay as they were.
[MySQL's optimizer switches](../language.md#mysql-none-in-batches) has the details.
