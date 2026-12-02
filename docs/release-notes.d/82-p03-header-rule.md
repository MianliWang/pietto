### The header rule leaves the grammar

The grammar no longer has the retired header lines or their seven words.
`pietto`, `mode`, `dialect`, `encoding`, `loose`, `checked` and `strict`
are ordinary names now, so a type, enum or enum member, shape, source,
query, constant or `def` may take one of them, and so may a reference to
a type or relation, as in `type mode = Int`, `mode: Int = 1` or
`from mode`, which the grammar refused before. Fields, `let` names and
`def` parameters already could.

A header line at the start of a file is still refused with PIE-P1000 in
every command, check mode, project and dependency package, with the same
message and suggestion as before, and `pietto migrate` still deletes each
header line that has no effect and refuses `mode loose` or `mode strict`
with PIE-P1011, writing the same bytes.

A line that only looks like a header line is still PIE-P1000, and at the
start of a file its message now names its first word, as any other line's
that starts no declaration: `mode fast`, `mode` alone, `pietto x`,
`pietto 1 2`, `dialect mode`, `encoding strict`, `dialect None`,
`dialect null` and `encoding True` each get ``Unexpected 'mode'; expected
a declaration, end of file or end of line.`` with its own first word,
instead of an error at the value; `dialect = 1` also gets ``A top-level
constant names its type: `name: Type = literal`.``; and `Mode`, `Dialect`
and `PIETTO` no longer get ``Keywords are lowercase: write `mode`.`` Header
lines out of order, repeated, indented or after a declaration keep their
messages.

Without the header rule at its start, the grammar recovers differently
from a syntax error before the first declaration. Where the first line
that is not blank or a comment starts no declaration, a later line or
declaration with an error may now get its own PIE-P1000 where the rest of
the file was skipped before: three lines `foo` get three errors where they
got two, and a blank line, `foo`, a valid `shape` and then `baz` get two
where they got one. In a file without lines that look like header lines,
every error reported before is still reported. Those lines take part like
any other line: `mode fast` then `pietto x` gets one error where it got
two, as `foo bar` then `qux x` always did, and `mode` then
`dialect postgres` gets two where it got one, the second ``Unexpected
'dialect'``.

`pietto lsp` completion now offers these words from the open buffer as
identifiers, like any other name. `pietto.ast_nodes.Header` and the
`header` field of `Script`, internal names, are gone.
