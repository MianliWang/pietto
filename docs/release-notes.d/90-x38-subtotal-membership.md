### Subtotal flags in membership tests and set operations

When a project tests `city in districts` or `city not in districts`, the editor
keeps PIE-S2393 on a subtotal key of `districts` and withholds the
[quick fix](../editor-lsp.md#quick-fixes). Adding a flag would give the test
two columns and cause PIE-S2105. This also applies to a local relation `let`
or a relation imported under another name.

In files and projects, the editor also withholds the fix on every operand
of `except` and `intersect`. Previously the fix could give a later operand
one more column than the first (PIE-S2342).
