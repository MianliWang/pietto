### Refuse hidden characters in change text

The SQL that `emit-change` writes is read by a reviewer before anyone runs
it. Text in a [change block](../language.md#change-blocks) could hold a
character that is not shown, or one that reorders the text around it, such
as U+202E. The reviewer then saw other text than the statement holds.

`check` and `emit-change` now refuse such text with `PIE-P1000` and name
the first character found.

```text
Use change text without invisible or direction-changing characters (found U+202E).
```

The refused characters are the soft hyphen, the bidirectional marks,
embeddings, overrides and isolates, the zero-width and other invisible
format characters, the line and paragraph separators, the interlinear
annotation marks and the tag characters. The
[language page](../language.md#change-blocks) lists their code points.
Text literals in queries are unchanged.
