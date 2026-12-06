### `pietto --help` no longer calls `pietto lsp` alpha

`pietto --help` now describes the `lsp` command as "serve editor
diagnostics over the Language Server Protocol", without the "(alpha)"
that `0.2.3` printed: from the freeze release `0.2.3` its protocol is
frozen, and only the editor features that
[editor support](../editor-lsp.md) names stay alpha. Only the help text
changes, as [the CLI](../spec/compatibility-policy-v1.md#the-cli) allows
in a `0.2.x` release; the command, its options and its output are
unchanged.
