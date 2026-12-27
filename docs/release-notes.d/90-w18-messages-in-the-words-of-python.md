### Messages answer Python's words with Pietto's

A message that refuses a word of Python now says how Pietto writes it, with your own names in it.

```text
Unknown function: name.strip; write `trim(name)`, which takes the spaces from both ends
Unknown field: at.year; write `year(at)`
Unexpected '{'. Write the values in parentheses, `kind in ("view", "buy")`.
Invalid operands for operator or: expected Bool operands; `or` joins two tests: write `coalesce(note, "none")`, ...
```

- About 175 words have an answer: methods of a text and of a date (`strip`, `startswith`, `zfill`, `weekday`,
  `strftime`), functions of Python, pandas and numpy (`fillna`, `np.where`, `cumsum`, `shift`, `rolling`,
  `mode`, `re.search`), operators and literals (`//`, `**`, `is True`, `in [...]`, `{...}`, f-strings,
  `0x10`), named arguments (`max(m, default=0)`) and statements (`for`, `try`, `class`, `lambda`).
- Nine messages pointed elsewhere. `n // 2` named `a / b`, which gives -3 for -7 where Python gives
  -4; it now names `(n - (n % 2 + 2) % 2) / 2`. `"a" in t` said that the relation `t` is unknown, `n ** 2` spoke of
  `count()`, a set and a dict got the message for a block in braces, and `regexp_like` that there are no
  regular expressions; `matches(t, "a")` is the way.
- A way that a target does not take says so: `matches(t, "^[0-9]+$")` (not on SQLite).
- `day - relativedelta(months=m)` names `add_months(day, -m)`, and `n.diff(7)` reads seven rows
  back. A message uses `...` for an operand it cannot repeat, as in `count_distinct(...)` for
  `nunique(+1)`. It names omitted arguments, as in ``write `starts_with(t, "b")`; it leaves out `1` ``.
  If it cannot repeat them all, it says `it leaves out the other arguments`.
- For `day + timedelta(weeks=1, days=2)` the message names `days(9)`. For `n.clip(None, 5)` it
  names `min(n, 5)`. A text prefix is counted in characters, so `t.removeprefix("é")` starts
  the rest at character 2. A bound that can be None gets no `clip` edit, since pandas keeps
  the value on that row. For `n.rolling(4).sum().shift(5)`, the message says it leaves out `shift(5)`.
- An order in a way ends in a `unique(...)` key of the shape, as in `sum(m) window(order by order_id)`.
  Where the key is unknown or a JOIN can repeat it the message asks for a unique key and leaves
  the `suggestion` empty. In `max(t, key=len)`, `len` names the function even beside a field
  of that name. For `key=str.lower` and `key=str.upper`, the message explains why Unicode
  text can sort differently.
- A complete way is the JSON `suggestion`. A gap leaves it empty. Hints for SQL and pandas names
  such as `greatest` are now suggestions too.
- The editor offers a quick fix for a call that gives the same value and keeps the arguments.
  For `zfill`, the message explains when `lpad` works and offers no edit. A sign would move.
- A `def` of your own hides the word: with a `def strip`, `name.strip()` says ``write `strip(name)` ``.

A written day that does not exist is now an error of `check`: `day == "2026-02-30"` is PIE-S2105,
`"2026-02-30" is no day: February 2026 has 28 days`. Before, `check` passed it in a single file, whose SQL then
failed on the server or found no row, and a project was refused with
`comparison_types_not_admitted`.

What else can differ from 0.2.8: the text and the `suggestion` of PIE-P1000, PIE-P1005, PIE-S2102, PIE-S2103,
PIE-S2104, PIE-S2105, PIE-S2202, PIE-S2301, PIE-S2309, PIE-S2314 and PIE-S2350 where one of these words
stands. A set or a dict reports its opening brace alone, where each brace had an error. No code changed.
