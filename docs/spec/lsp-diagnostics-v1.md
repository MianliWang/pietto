# LSP diagnostics v1

`pietto lsp` is a Language Server Protocol server whose protocol is frozen and
whose editor features are alpha ([Stability](#stability)). This page specifies
its diagnostic protocol; [editor facts v1](lsp-editor-facts-v1.md) specifies
hover, definition, references, document symbols, workspace symbols, document
links, code actions, formatting, completion and
[optional editor features](lsp-editor-facts-v1.md#optional-editor-features). Neither contract adds
an editor facts format, a CLI JSON command, or any compiler semantics.

The server checks a document or project for editor diagnostics and facts,
formats an open buffer, completes the names that a place can read, a fixed
vocabulary and the identifiers of the open buffer, and answers a code action at a `source` with
the edit that writes its [emission contract
entry](lsp-editor-facts-v1.md#contract-help), which the client applies. It has
no range or on-type formatting, SQL
preview, execution, package, compiled-build or configuration-update
operation, and sends no `workspace/applyEdit` request. A request for an
unsupported method receives JSON-RPC `-32601` after initialization.

## Stability

From the freeze release `0.2.3` this protocol is frozen: its
[transport and lifecycle](#transport-and-lifecycle),
[initialization and roots](#initialization-and-roots),
[documents, paths and freshness](#documents-paths-and-freshness), the
publication of [diagnostics](#diagnostics) and its
[resource and trust boundaries](#resource-and-trust-boundaries). A `0.2.x`
release does not change the `pietto lsp` command, the JSON-RPC protocol and
its framing, the lifecycle, full-document synchronization, the UTF-16
position encoding or how compiler diagnostics are published.

Opt-in incremental synchronization, partial project analysis and the editor-only
[catalog](diagnostics.md#editor-only-messages) stay alpha:
`Not checked: ...` and the messages of the [diagnostics](#diagnostics)
table before `project error:`, which reports a CLI input error. So do the
editor features of [editor facts v1](lsp-editor-facts-v1.md#stability).
A `0.2.x` release may change the capabilities that `initialize` advertises
beside `positionEncoding` and the default `textDocumentSync`, which diagnostics partial
analysis publishes, and the text of an editor-only message. Editor consumers
must not infer facts or stability beyond the advertised, specified
capabilities.

## Transport and lifecycle

The command is `pietto lsp`; `pietto lsp --stdio` is an equivalent spelling.
It uses JSON-RPC 2.0 over standard input and standard output with LSP
`Content-Length` framing and UTF-8 request bodies. Standard output contains
only framed JSON-RPC messages. A malformed header or truncated frame writes
`pietto lsp: invalid message header; stopping` to standard error and exits
with status 1. Invalid JSON produces JSON-RPC `-32700` and does not by itself
end a valid session; so does a body whose arrays and objects nest more than
1000 deep, on every supported Python. Batch requests are rejected with
`-32600`. An error
inside Pietto does not end the session either: the server writes
`pietto lsp: internal error; continuing` to standard error (`0.2.3` also
wrote the Python traceback; from `0.2.4` no traceback follows). If the error
stops the analysis of a document or root, or the storing
or publishing of its result, that document or root keeps no facts and clears
every diagnostic set it had published, so none stays on a newer text, and
the next document event analyses it again. A request that the error stops
receives JSON-RPC `-32603` `Internal error`, and a notification that it
stops is handled no further. Closed standard output still ends the session
with status 1, and an interrupt is not caught. A standard error that cannot
be written changes none of these outcomes.

The session begins in the uninitialized state. `initialize` is the sole
accepted request there; another request receives `-32002`. A successful
`shutdown` request returns `null`, stops pending analysis, and moves the
session to the shutdown state; later requests receive `-32600`. The `exit`
notification ends with status 0 only after shutdown, and with status 1
otherwise. Unknown notifications and `$/cancelRequest` add no behavior.

In `0.2.3` the successful `initialize` result has exactly these advertised
capabilities; [Stability](#stability) states which of them a `0.2.x` release
may change:

```json
{
  "positionEncoding": "utf-16",
  "textDocumentSync": {"openClose": true, "change": 1},
  "completionProvider": {},
  "hoverProvider": true,
  "definitionProvider": true,
  "documentSymbolProvider": true,
  "documentFormattingProvider": true,
  "workspaceSymbolProvider": true,
  "documentLinkProvider": {"resolveProvider": false}
}
```

It also includes `serverInfo` with name `pietto` and the running package
version. `change: 1` means full-document synchronization. The empty
`completionProvider` declares no trigger characters and no resolve request.
A later release adds `"codeActionProvider": true`, for the
[contract help](lsp-editor-facts-v1.md#contract-help), and
`"referencesProvider": true`, for the readers of a source field in the
[column lineage](lsp-editor-facts-v1.md#column-lineage). From `0.2.9`,
`completionProvider` is `{"triggerCharacters": ["."]}`: a dot asks for the
[columns of the input before it](lsp-editor-facts-v1.md#names-of-the-place).
In `0.2.10`, clients can negotiate signature help, inlay hints, full semantic
tokens and rename separately. A client that requests none receives none of these
providers. The servers in the published wheels through `0.2.9` omit them.

## Initialization and roots

`initializationOptions.projectRoots` is optional. If present, it must be a
list of distinct absolute filesystem paths. Paths are normalized and resolved
for duplicate detection, so two spellings of a directory, including a symlink,
are not distinct. Any other shape, a relative path, or a duplicate returns
`-32602` with:

```
projectRoots must be a list of distinct absolute paths
```

No option or an empty list means that no project roots exist. The server never
derives roots from a workspace folder, current directory, URI, or configuration
file. Roots are fixed for the session; changing them requires a new server.

For every root, the server uses the same project selection as
`pietto check --project ROOT`. It publishes diagnostics for selected open and
closed modules. A `schema_version = 4` package root is checked, from
`0.2.5` and under the alpha change clause of this page, as `check --project`
checks it, as its package tree: every module of the root package and of every
dependency is published at its project-relative path. A selected module with
exactly one open `file:` URI uses that whole unsaved buffer as a diagnostic
overlay; in a package root only a module of the root package does, and a
dependency's module is always read from the bytes its pin verified. The
overlay changes no source file and is never a trusted source read,
compilation input, emission input, package input, or execution input. When the
package step refuses the tree, such as for a pin that no longer matches, the
server publishes that `check --project` error at its path, here the package's
`pietto-package.toml`, and the root selects no module; it never writes a pin.

For a schema-version-2 project and a schema-version-4 package root, partial
analysis may omit an erroneous module and its direct or transitive importers,
then check the remaining modules; in a package root an import target,
`package:` included, names the module it resolves to by its project-relative
path. It uses at most five passes, and an error that only a further pass would
find is not shown. An omitted importer receives the
Information diagnostic described below. Schema version 1 retains the
command-line all-or-nothing project behavior, and schema version 3 is
refused at `pietto.toml` with `config_schema`.

The selection of a schema-version-1 or -2 project can meet a path that it cannot
use, such as a link without a target or out of the project, a second name of a
selected file (the first in path order stays), a directory whose name ends in
`.pietto`, or a directory that it cannot list. `pietto check --project` then
stops with an input error at that path and checks no module. The server
publishes the same error there, but not at a path that another root selects. In
a schema-version-2 project partial analysis omits the path like an erroneous
module and checks the others. A module below a directory that the root cannot
list is not selected, so its importers show an unresolved import. A
schema-version-1 root selects no module until the path is gone or excluded.

The server does not watch the disk. While another program changes a directory,
the server lists it again for up to about a tenth of a second. A directory that
still changes then shows an input error like the paths above, and so does a file
that changes while the server selects and reads it. On Windows so does a file
whose directory, or one between that and the root, changes while the server
opens the file. These errors stay until the next document event in that root. If
the directory is the root itself, or the file is `pietto.toml`, the root selects
no module until then.

A document event starts the analysis of each root whose directory contains the
document. Each analysis also lists the roots above and below its own. If one of
them now selects other files than before, the server analyses that root again.

A document that no configured root selects is checked as the equivalent of
`pietto check FILE` against its whole open text, also from the analysis on in
which its root stops selecting it. An isolated module can
therefore show unresolved-import diagnostics until its root is configured.
A document that one root selects gets that root's project check, with its
open buffer; one that two or more roots select gets only the roots-conflict
diagnostic below, and one open under several URIs the URI-alias rule below.

## Documents, paths, and freshness

The server consumes `textDocument/didOpen`, `textDocument/didChange`, and
`textDocument/didClose`. `languageId` is not an admission check, but a contract
or a snapshot that the [`[contract]` table](pietto-config-v1.md#contract-table)
of a root names is not checked as Pietto source, as [contract
help](lsp-editor-facts-v1.md#contract-help) states. That section also has the
only requests that the server sends to the client. By default a supported
change has exactly one `contentChanges` item with a string `text` and no
`range`; an empty text string is valid. A ranged change, an empty or multi-item
`contentChanges` list, or another malformed change refuses the document until
a new `didOpen` arrives. The refusal publishes the editor-only message in the
table below.

A client can opt in to incremental synchronization with
`initializationOptions.incrementalSync` set to the boolean `true`.
The server advertises `textDocumentSync.change` 2 and registers contract
changes with the same sync kind. Other clients keep 1. In incremental mode
a nonempty list can mix replacements and ranges. The server applies the
changes in order and checks the final text. Each range refers to the
buffer produced by the preceding edits. Lines and UTF-16 character offsets
start at zero. CRLF, CR and LF each end one line. An initial BOM counts
as a character. A character past the end of a line means the end of that
line. Only a range edit may include `rangeLength`. It counts UTF-16 units
in the replaced text, including both units of CRLF.

A missing line, reversed range, split surrogate pair, incorrect length
or malformed change refuses the entire notification. Range edits also
require a buffer and replacement free of unpaired surrogates. Within one
notification the sum of the UTF-8 buffer sizes before each range edit must
fit in 64 MiB. Send a whole replacement for a larger batch. After a refusal
the client must reopen the document.

When document versions are integers, a change whose version is no newer than
the stored version is ignored. A change of a document that is not open is
ignored too, unless one of the next 100 document events opens that document:
some clients send the first change before the open, that of each file where one
edit changes several. The last such change then applies to the opened text under
the same version rule. In incremental mode all changes since the first pending
one replay in order if the open arrives within that first change's window.
A close of the document drops it. A diagnostic set
calculated for an older document epoch is dropped, rather than published after a
newer open, change, or close. Each published set for a versioned open document
carries that document version.

Positions use zero-based UTF-16 code units. Pietto source locations are
converted from their one-based source positions; CRLF, CR, and LF are line
breaks, astral characters use two UTF-16 units, and ranges clamp at the last
available position. An opened buffer retains a leading U+FEFF in its shown
range, while a closed disk document does not. Unpaired UTF-16 surrogate code
points in an opened buffer are replaced by U+FFFD before checking.

Only `file:` URIs map to filesystem paths. `localhost` is local; on Windows,
drive-letter, UNC, and `wsl$` file URIs map through Windows path rules. Other
URI schemes, and a `file:` URI that does not parse, such as
`file://[::1/x.pietto` with an unclosed host bracket, map to no path and remain
standalone documents.

An opened document whose path lies under the real path of a configured root,
but under no root as configured, takes that root's spelling, as when a root is
a symbolic link and the editor opens a file under its target. Only the root is
resolved, never the file's own links, and a path under the real paths of two
or more roots keeps its spelling.

Roots are compared the same way when they select files: two roots select
one file when its path under one root, with that root replaced by its real
path, is the real-path form of a path that the other root selects. A root
nested in another through a symbolic link therefore selects the other's
files below it, and each root's spelling of such a file receives the
conflict diagnostic below. This applies only to a spelling that a root
selects as written: a document open under a spelling that no root selects
is checked as if no root selected it, even where roots select its file
under other spellings.

One logical file may not choose a winner among aliases. If multiple configured
roots select it, or a file that a root selects or publishes diagnostics for is
open under multiple URIs, each relevant URI receives only the corresponding
editor-only conflict diagnostic. A root's project check reads a selected
file's buffer when the file is open under exactly one URI, also when another
root selects it, and its disk content when it is open under two or more
URIs. A file without such a root has no project check: it is checked as
its own file under each URI it is open under, each with its own
diagnostics. Before a previously owned
URI is replaced by a diagnostic set for the same path, the server clears the
unowned stale URI first.

## Diagnostics

The server emits `textDocument/publishDiagnostics` with the URI, ordered
diagnostics, and a version when one is available. Compiler diagnostics preserve
the existing diagnostic code, compiler order, source range, and `source` value
`pietto`. Error severity is LSP `1`; warning severity is LSP `2`. The displayed
message is the compiler message plus a newline and suggestion only when that
suggestion is not already a substring of the message. One message differs from
that of the command line: in a document that is checked alone, PIE-S2902 names
the lines of the two models, `line 4 and line 6`, where `pietto check FILE` names
`FILE:4 and FILE:6`.

For PIE-S2308 in HAVING and PIE-S2321 in ORDER BY, the compiler can suggest
an existing SELECT alias when exactly one selected aggregate matches the
repeated call. This applies to simple grouped queries with one input and
no local bindings. For example, after `select revenue = sum(amount)`, the
editor shows the same suggestion to use `revenue` for `having sum(amount) > 0`
as the CLI and its JSON `suggestion` field.

If the client sets
`capabilities.textDocument.publishDiagnostics.relatedInformation` to `true`, a
diagnostic with related locations includes ordered
`relatedInformation` items: in a project those of its JSON document, and in a single file the
JOIN or the window that repeats the rows of an aggregate (PIE-S2381). Without that
capability the field is omitted.

Project loading/configuration errors are not compiler `PIE-*` diagnostics.
They are the CLI's input errors, published as
`project error: <kind>: <message>`.
They publish at their named file when present, otherwise at `pietto.toml` when
it exists, otherwise once through `window/showMessage` as
`Pietto project root <root>: <messages>`.

The following diagnostics have no `code`, use `source: "pietto"`, LSP Error
severity `1`, and a zero-length range at the document start unless noted
otherwise. They do not reserve a `PIE-*` code. The first five are
editor-only messages; the last publishes a CLI input error and is not one.

| Condition | Message |
| --- | --- |
| Two or more roots select one file | `This file belongs to <n> project roots: <roots>. Keep one of them in projectRoots.` |
| One file that a root selects or publishes diagnostics for is open under two or more URIs | `This file is open under <n> URIs: <uris>. Keep one of them open.` |
| A case-insensitive path represents two or more selected names that differ only by letter case | `This file is selected under <n> names that differ only in letter case: <names>. Rename one of them.` |
| Unsupported `didChange` in full sync | `Pietto needs whole-document changes; reopen this file.` |
| Invalid batch in incremental sync | `Pietto could not apply these edits. Reopen this file.` |
| Project loading/configuration failure | `project error: <kind>: <message>` |

In the first three, `<n>` is `two` for two items and the number in digits
for more, and the list names every item, the last after ` and ` and the others
separated by `, `: the roots in their `projectRoots` order, and the URIs and
the names in code-point order. They replace every ordinary
diagnostic for the affected file; they do not select a root, URI, filename, or
buffer winner.

When partial project analysis skips an importer, it instead receives one
Information diagnostic: `Not checked: this module imports <file>, which has
errors.` It has LSP severity `3`, `source: "pietto"`, no `code`, and the
range of the import. `<file>` is an omitted module that has errors: another
import can have errors of its own and is not named. More than one file is
listed in code-point order using the ordinary English list form.

## Resource and trust boundaries

The server reads and analyzes input for diagnostics and detached editor facts. It
does not write documents or files, open database connections, emit SQL,
compile, package, execute, discover a workspace root, or use editor text as
trusted bytes. Formatting, code actions and rename return proposed edits.
Only a client can apply them. Rename checks the edited sources in memory.
A selected project still applies its normal source-selection,
read, parse, semantic, and import rules to every non-overlay input.

The fact requests use detached facts from the same analysis, formatting uses
only the buffer it formats, completion a fixed vocabulary, the open
buffer and its last facts, and contract help the contract and the catalog snapshot that
`pietto.toml` names, under [their contract](lsp-editor-facts-v1.md). The protocol provides
no general editor-model artifact, semantic-metadata dump or backend capability
state.
Consumers must not depend on private server implementation details.
