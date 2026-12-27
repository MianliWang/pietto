### A parameter that is None takes every value beside it

On PostgreSQL and MySQL an operator over a header parameter that is `None` gives `None`.
`execute()` took such a parameter for the number 0 where it computed the range of the result, and
so refused some values of another parameter, which it now takes:

```pietto
query growth(before: Int | None, after: Int):
    from accounts
    select id, grown = before - after
```

| `parameters` | 0.2.8 | Now |
| --- | --- | --- |
| `{"before": None, "after": -(2**63)}` | PIE-R1004 `slot_value_out_of_range` | runs, and `grown` is `None` |

`slot_value_out_of_range` now stands only for a refusal that a value causes. A binding that fails
a check of Pietto's own has the detail `internal_<label>`, which is a defect to report
([Parameters](../execution.md#parameters)).

### A parameter beside a text of more than 16,383 characters on MySQL

`compile_query` took a MySQL `concat` or `replace` with a header parameter whose other operands can
alone pass 16,383 characters, and `execute()` then refused every value of the parameter, `""` and
`None` too. The statement now has the wider cast that the same query has with the value written in:

```pietto
query labels(suffix: Text | None):
    from accounts
    select id, code = concat(lpad(name, 20000, "0"), suffix)
```

| `parameters` | 0.2.8 | Now |
| --- | --- | --- |
| `{"suffix": "x"}` | PIE-R1004 `slot_value_out_of_range` | runs |

The query is refused when it is compiled where no value could make it fit, as the query with the
value written in is:

| MySQL project query, `p: Text` a header parameter | 0.2.8 | Now |
| --- | --- | --- |
| `lpad(p, n, "0")`, `n` a `BIGINT` | each value PIE-R1004 | PIE-B1002 `lpad_width_out_of_range` |
| `concat` of `p` and a text that can pass 16,777,216 characters | each value PIE-R1004 | PIE-B1003 `call_signature_not_admitted` |
| `replace(s, "a", p)` with such a text `s` | each value PIE-R1004 | PIE-B1002 `text_replace_result_out_of_range` |
| `lag(v, 1, p)`, `v` only a literal or a parameter, or a text that can pass 16,383 characters | each value PIE-R1004 | PIE-B1003 `window_default_not_admitted` |

`replace(s, p, "")` over a text `s` that can pass 16,383 characters ended in PIE-R3005 once a row
had more, and now runs. See [Parameters](../execution.md#parameters).
