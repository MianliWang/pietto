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

The refused characters are the code points that Unicode 16.0 lists as
ignorable by default, the line and paragraph separators and the
interlinear annotation marks. The first group holds the soft hyphen, the
bidirectional marks, embeddings, overrides and isolates, the zero-width
characters, the fillers, the variation selectors and the tag characters.
Change text therefore cannot hold an emoji that needs U+FE0F, U+200D or
tag characters, or text that needs U+200C or U+200D, such as Persian.
Characters that only look like a space, such as the no-break space
(U+00A0) and the Braille blank (U+2800), are still accepted. The
[language page](../language.md#change-blocks) lists the code points.
Text literals in queries are unchanged.
