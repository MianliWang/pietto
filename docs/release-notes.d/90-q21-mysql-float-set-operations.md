### Set operations over Float rows in MySQL projects

A MySQL project now emits `union distinct`, `intersect` and `except`, with
`distinct` or `all`, over rows that hold a `Float`, a `percent_rank` or
`cume_dist` result included, but not one that comes from a `stddev`,
`variance`, `pvariance` or `pstdev` result (PIE-B1003
`variance_key_not_admitted`). PostgreSQL emitted them before; MySQL refused
them (PIE-B1003 `set_row_types_not_admitted`).

```pietto
query gone:
    except distinct:
        from last_week
        from this_week
```

`-0.0` and `0.0` are one value in these sets, as in every comparison. MySQL's
own set operators keep the two apart, so the SQL groups the rows of a UNION ALL
by `x + 0e0`, with a tag for the operand that each row comes from
([MySQL Float sets](../language.md#mysql-float-sets)). A `Float` column shows
the value of some member of its group, as on PostgreSQL.

The JSON document of such a statement has new token roles in `ranges`:
`set_zero`, `set_tag_open`, `set_tag_label`, `set_number_label`,
`set_member_open`, `set_member_close`, `set_group_open`, `set_group_scope`,
`set_group_qualifier`, `set_group_column`, `set_having_open` and
`set_having_close`
([project JSON](../spec/project-cli-json-v2.md)). The suggestion of
`set_row_types_not_admitted` no longer limits a `Float` set.

Sets without a `Float`, UNION ALL and every other target keep their SQL.

Such a query compiles, exports and runs as any other. MySQL R2 `save_recoverable`
and `recover` refuse it with PIE-R1004 (`detail` `recovery_form_not_admitted`, or
`refinement_comparison_not_admitted` for a `distinct` form), as for the other forms that
MySQL opened.
