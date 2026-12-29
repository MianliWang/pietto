### Signatures, type hints, semantic highlighting and rename

Editors can negotiate four more alpha features with `pietto lsp`.
[Signature help and inlay hints](../editor-lsp.md#optional-editor-features)
show call parameters, inferred types and when a measure read is
non-additive. Semantic tokens distinguish model members and constants.
Rename proposes checked edits for local names, fields, outputs and tables.
Ambiguous, incomplete or package-dependent scopes get no rename.
Clients that do not request these features keep their existing providers.
