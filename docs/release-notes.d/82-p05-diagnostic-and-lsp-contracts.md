### What freezes in diagnostics and `pietto lsp`

From this release, each diagnostic code, its severity in each check mode
and context and the rule that places its location are frozen, and so are
the orders of several diagnostics that the [diagnostics
reference](../spec/diagnostics.md#order-of-diagnostics) lists; it also names
the orders that are not promised, such as that of different relations'
errors in a project check. Message and hint texts and suggestions may change
in any `0.2.x` release, and a code is never reused for another meaning, so
the retired PIE-S2316 and PIE-S2322 are not reused either. The PIE-R codes
of `pietto.execution` freeze with its error classes: `RequestRejected`,
which also carries the PIE-R2xxx refusals of the checks that `execute()`
runs itself, `AttemptFailed` and `HandleMisuse`; the PIE-R1004 refusal of a
result wider than one batch (`LIMIT`) stays on the PostgreSQL and MySQL
routes only.

The protocol of `pietto lsp` is frozen: the command, the JSON-RPC framing,
the lifecycle, initialization and project roots, full-document
synchronization, UTF-16 positions, documents and their freshness, how
compiler diagnostics are published, and its resource and trust boundaries
([stability](../spec/lsp-diagnostics-v1.md#stability)). Its editor features
stay alpha: hover, go-to-definition, document and workspace symbols, links
on import paths, completion and formatting of the open buffer, with partial
project analysis and the five editor-only messages. A `0.2.x` release may
change the capabilities that `initialize` advertises for them, what
completion offers, the text of a hover, the details of a symbol, which
diagnostics partial analysis publishes and the text of an editor-only
message; formatting always gives what `pietto fmt` prints.

`pietto.cli.main(argv: Sequence[str] | None = None) -> int`, which runs the
`pietto` command and which the VS Code extension calls to start the server,
is a documented entry point. The extension's language sync script gets a
tool contract that holds only within `0.2.x`: it names the lexer, parser,
indentation and `parse_source` names and the files that the script reads,
and `0.3.0` retires it
([editor support](../editor-lsp.md#the-pietto-extension-for-vs-code)).

- This change is to documentation only: it changes no output, diagnostic
  or message of `pietto lsp`, and no code is added or removed.
