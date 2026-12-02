### `fmt` normalizes the spaces inside a line

`pietto fmt` now writes no space before `,`, `)` and `:`, after `(`,
around `.` and the `=` of a named type argument, or after a unary `+` or
`-` or the `@` of an annotation; one space after `,` and `:` before
another token on the line other than `)`; one space on each side of
`==`, `!=`, `<=`, `>=`, `<`, `>`, any other `=`, `->`, `|`, `*`, `/`,
`%` and a binary `+` or `-`; and one space for any other gap that holds
spaces or tabs.

A named type argument is written as a keyword argument is in Python:
`Decimal(9, scale=2)` stays as it is, and `Text(max = 255)` becomes
`Text(max=255)`. The gap between two `-` signs, or between a unary sign
and the sign after it, becomes one space if it holds spaces or tabs and
stays empty if it holds none, so `a - -b`, `+ +x` and `- +x` stay as
they are and never become `a --b`, `++x` or `-+x`, and `a--b`, which
becomes `a --b`, keeps its PIE-P1009 warning.

A blank line written under the comment lines that open a file, such as a
license, now stays, one at most, instead of that comment joining the
first declaration.

The formatting edit of `pietto lsp` (alpha) changes the same way, since it
gives the bytes that `pietto fmt` prints.

- Breaking: `pietto fmt --check` and `pietto fmt --check --project` may
  report a file that the last release accepted as formatted, such as one with
  `def f(x:Int)`, `a+b` or `Text(max = 255)`. Run `pietto fmt --write` (or
  `pietto fmt --write --project ROOT`) once after upgrading.
- Unchanged: the program stays the same, so `check` reports the same
  diagnostics apart from their positions and `emit-sql` writes the same
  SQL.
