### String endings and syntax diagnostics

A physical line ending after a backslash now ends the line of a string
consistently for LF, CRLF and CR. PIE-P1000 marks the opening quote of
an unterminated string. Use `\n` for a line feed inside a value. An
unsupported escape reports control characters and invisible marks in
escaped form.

PIE-P1000 now explains empty query parameter lists, a missing comma
between typed query parameters, parameters on a table and misplaced
input aliases. For example, `left join orders as o on ...` points at
`as` and suggests `let o = orders` followed by `left join o on ...`.
An indented continuation after an inline list explains how to write a
block. Valid source keeps its meaning. RG-SYNTAX-1 records the changed
diagnostic text for malformed declarations in the conformance corpus.
