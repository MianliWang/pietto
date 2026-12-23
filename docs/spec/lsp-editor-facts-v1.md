# LSP editor facts v1 — implementation contract

ED.02 approves the standard-LSP, ephemeral-snapshot direction for the selected
editor work: hover, go-to-definition and document symbols. ED.03 adds
[workspace symbols and document links](#workspace-symbols-and-document-links),
which read the same snapshots, and [formatting](#formatting) of the open
buffer and [completion](#completion) from a static vocabulary and, under
ED.09, the open buffer's identifiers, which read none. This
alpha contract is implemented by `pietto lsp`. It adds no CLI command, JSON
artifact, or post-alpha compatibility promise. [LSP diagnostics
v1](lsp-diagnostics-v1.md) continues to specify the diagnostic protocol.

## Stability

From the freeze release `0.2.3` the surfaces of this contract stay alpha:
[formatting](#formatting) of the open buffer, document symbols,
[workspace symbols and links on import paths](#workspace-symbols-and-document-links),
[completion](#completion), and the [hover and definition facts](#first-facts).
A `0.2.x` release may change the capabilities that `initialize` advertises for
them, what completion offers, the text of a hover and the details of a
symbol. Formatting always follows `pietto fmt`: its edit gives the bytes that
`pietto fmt` prints for a file of the buffer's text. The protocol that carries
these requests is frozen with
[LSP diagnostics v1](lsp-diagnostics-v1.md#stability).

## Boundary

The server keeps one immutable, in-process snapshot for an analysis
of one current document or project epoch. It answers the standard LSP
`textDocument/hover`, `textDocument/definition`,
`textDocument/documentSymbol`, `textDocument/documentLink` and
`workspace/symbol` requests, the fact requests, only from such snapshots. The
fact requests do not parse, analyze, check a project, build IR,
read disk, select a root, or fall back to a name lookup. Formatting, the one
request that parses, parses only its own buffer. Completion reads no snapshot,
disk file or root and parses nothing: it answers one fixed vocabulary and the
identifiers of the request's open buffer.

The snapshot is not serialized, returned as an artifact, retained across a
server session, or shared with another process. It holds detached values only:
URI, document/root epoch, source ranges, declaration kind, display/type text,
and exact target identity, including the module that an import path resolves
to. It never exposes AST, semantic/project result,
overlay source, trusted opened bytes, source carrier, or resolver object.

The Semantic Metadata Artifact v1 is not this snapshot: it is single-file,
requires parse, semantics and IR success, and deliberately exposes no partial
facts. The project relation-column view also cannot supply this contract: it
has no use ranges, overlay/version identity, or partial-project facts. Neither
format changes here.

## Snapshot admission and invalidation

A server makes a snapshot only from the same analysis that produces the
current diagnostics. A single file has facts only when its check succeeds, and
uses the existing semantic result. For an explicit-module project, the editor
check projects facts from its final partial-analysis pass, only when that pass
does not stop and stays within the recursion limit;
`ProjectDiagnosticsReport` remains diagnostics-only. From `0.2.5`, under this
page's alpha change clause, a `schema_version = 4` package root, checked as its
package tree as [LSP diagnostics v1](lsp-diagnostics-v1.md) states, projects
facts as an explicit-module project does. The editor pass projects no facts
for a legacy-flat (`schema_version = 1`) root, so its selected modules have
none.

Every entry binds its selected-root identity, exact source URI, document epoch,
and overlay provenance. A snapshot is discarded on open, change, close, root
conflict, URI or selected-name conflict, refusal, observed configuration/source-selection change, or a
newer analysis epoch. A failed or omitted module, or one with an error of its
own, produces no facts. Any other module keeps its facts from that pass,
except a type use whose canonical type is unknown, as when an alias base or an
imported name is unknown, ambiguous, blocked or cyclic. A use whose target
belongs to a module without facts has neither hover nor definition. The server
does not replace an ambiguous overlay with disk text.

There is no filesystem watcher or configuration-update method in this version.
Closed project files belong to the most recent observed root epoch; document
notifications trigger reanalysis. Requests do not inspect disk to detect an
otherwise unobserved external edit.

The projection preserves every retained exact occurrence and its source
order. It must not deduplicate uses by spelling, canonical name, type, path,
or target. A lookup whose range covers more than one retained fact, or whose
identity is absent, returns no result.

Returned locations retain the unique open URI spelling for their document;
closed project targets use their filesystem URI. A canonical path must not
replace the URI of an unsaved buffer. Conflicting selected names suppress
both that document's facts and uses that would navigate to it. Facts follow
the unit whose analysis produces the document's diagnostics: a URI that
receives the URI-alias conflict diagnostic has no facts, and no use navigates
to its path. A URI whose document is checked as its own file, with
diagnostics of its own, answers from its own buffer, and a target in that
buffer is returned under that URI, never under another spelling of its path.

## First facts

The first definition-capable facts are only these exact resolution paths:

| Context | Use | Exact target |
| --- | --- | --- |
| Single file or schema-v2 project | the shape name in `create table sales: Sale` inside a `change` | the same file's unique validated shape declaration, only if the snapshot also retains that exact declaration and range. Hover `shape Sale` |
| Single file | `FromClause.span` | `SemanticModel.from_resolutions[from_clause]`, then that authored declaration's span. A block-local relation and the internal source of a typed VALUES body have no hover or definition target. |
| Single file | `TypeExpr.span` at occurrence 0 | `SemanticModel.type_resolutions[type_expr].definition`; a builtin or unresolved type has no target |
| Single file | a JOIN relation's field read: the span of a `NameExpr` or `DottedNameExpr` at occurrence 0 | `SemanticModel.relation_joins[relation].field_reads[expression]`, which names the input and its field; when that input is a `SourceDef`, the `RowField.definition` of that field in `source_row_schemas`, the shape field's span; another input has no target. Hover `field NAME` |
| Single file | a relationship call: the span of `CallExpr.callee` at occurrence 0 | the call's `RelationshipCallInfo.template.declaration` in `SemanticModel.relationship_calls`. Hover `relationship NAME` |
| Single file | a field read outside a JOIN relation, a `let` use, a `def` call or parameter, a relationship parameter, or a relationship call's argument | no fact. The model keeps a field read outside a JOIN relation and a `let` use only by name or as types (`let_scopes`, `expression_value_types`), inlines `def` calls before analysis, and keeps a relationship template's parameters only as shapes. A relationship call's argument does name a retained input occurrence (`RelationshipCallInfo.arguments`), but this version does not project it |
| Schema-v2 project | relation `FromClause.span` | the owning module environment's `find_from_clause`, then `target_symbol.target_occurrence`; for a relation let, that occurrence's authored `LetRelationDef`, hover `let NAME`; a table-function input or an Unnest let has no fact |
| Schema-v2 project | `TypeExpr.span` | the owning module type environment's `find_type_expr`, then `direct_symbol.target_occurrence`; a builtin or missing direct symbol has no target |
| Schema-v2 project | a name that a `let` value, `select` item or `where` of a relation without JOIN reads, at occurrence 0 | the module semantic facts' `ProjectModuleExpressionReferenceFact` whose status is `concrete` and whose bucket holds exactly one candidate: an input field, hover `field NAME`, whose target is its `field_def` when the relation's FROM resolves to a source and otherwise none; or a `let` binding, hover `let NAME`, whose target is that binding. A selected-output candidate or any other bucket has no fact |
| Schema-v2 project | a read of a JOIN relation, a `group by`, `order by` or window read, a `def` call or parameter, a relationship call or parameter | no fact: the module semantic facts leave a JOIN relation's reads deferred, the projection reads no group, order, window or relationship-call fact, and `def` calls are inlined before analysis |

The project target is valid only when its declaration occurrence belongs to a
module with facts in the same selected-root analysis. A bare module path,
name, import alias, re-export, field, let, parameter, or same-spelling
declaration is never used to choose a replacement target.

Hover may return a plain-text declaration kind and canonical type/display text
only when the snapshot holds both a unique source range and that exact fact. It
does not infer a type from a name or emit a partial approximation. Definition
returns one standard `Location` only for a retained exact target; otherwise it
returns `null`.

Document symbols list retained named top-level declarations in authored source order.
Until a separate source-range fact exists, both `range` and `selectionRange`
are the declaration's full span. Symbols have no definition target merely
because they are shown.

A checked `change` appears in the same order as queries, sources and shapes.
Its symbol has kind 5, detail `change NAME` in hierarchical results and the
full authored block range. The statements inside it, physical table and
column names, and literal values contribute no symbols or navigation targets.
These facts neither describe a live database nor authorize execution.

A checked `check` block appears in the same order, in a single file and in a
project module alike. Its symbol has kind 5, detail `check NAME` in
hierarchical results and the full authored block range.

## Workspace symbols and document links

`workspace/symbol` answers from every current snapshot once no analysis is
scheduled or running (see [Fail-closed request
behavior](#fail-closed-request-behavior)). Its result is a
`SymbolInformation[]` with one item for each retained declaration that
document symbols list for its document: the declaration's `name` and `kind`,
and a `location` with the document's URI and the declaration's full span as
its `range`, as in a flat document symbol. The URI follows the rule for
returned locations above: the unique open URI of the document, or the file URI
of a closed module. The order is fixed: the roots in `projectRoots` order,
each root's modules in the order `pietto check --project` selects them, then
the documents checked as their own files in URI code-point order, and within
each document its declarations in source order. LSP 3.17 fixes no order, and
3.18 leaves ranking to the editor, so this one is the server's fixed analysis
order, in which documents checked as their own files come after every root.
Every occurrence is kept: two modules, or two buffers checked as their own
files, that declare one name each list it, and no root, URI or buffer wins. A
document or module without facts lists nothing: a failed or omitted
partial-project module, one with an error of its own, each module of a
legacy-flat root or of a root whose check could not run, a refused document,
and a document that shows a root, URI or selected-name conflict diagnostic.

The query is matched by one rule. A declaration matches when every character
of `query` appears in its name in the same order, not necessarily adjacent,
where an ASCII letter matches its other case and no other character is folded;
an empty `query` matches every declaration. So `AU` and `act` match
`active_users`, and `tca` does not. The client may filter and rank the result
again. LSP 3.17 sets no match rule. LSP 3.18 advises, without requiring it, a
case-insensitive match of the query's characters in order and no prefix,
substring or similar strict match, and this rule is that match for Pietto
names, which are all ASCII: folding ASCII letters ignores case in every name.
A query character outside ASCII matches no name; folding the query by Unicode
case rules would let a character such as U+212A KELVIN SIGN match `k` and
would make the result depend on a Unicode version. A `query` that is not a
string returns JSON-RPC `-32602`. There is no `workspaceSymbol/resolve` and
no partial result.

`textDocument/documentLink` waits and refuses as the other requests on one
document do. Its result is a `DocumentLink[]` with one link for each import
statement of the document that the module graph of the same selected-root
analysis resolved, in source order. The link's `range` is the import path's
string literal, quotes included, and its `target` is the URI of the module
whose project-relative path is the import string exactly, character for
character, as `pietto check --project` resolves it; no path is built from the
string. In a `schema_version = 4` package root (from `0.2.5`), the target is
the module that the import resolves to, at its project-relative path, as
`pietto check --project` resolves it: a `package:` target leads to the
dependency's module, and any other target in a module of a dependency to that
package's own module. The target URI follows the rule for returned locations above. Each
import statement is one link however many items it imports, and two statements
that import from one module are two links.

Links are facts of the importing document, so a module of a legacy-flat root,
an omitted module and a module with an error of its own, which includes one
that imports a path no selected module has, have no links. Nor has a document
checked as its own file, even with facts: a single file resolves no import
(PIE-S2708 warns at each one). The target needs no facts of its own, as a link
names a module and not a declaration, and LSP 3.17 asks only that a target be
a URI: a module with an error of its own is a target. No link leads to a
module that the analysis left out, to a path that two selected names share, to
a module whose path shows a root or URI conflict diagnostic, or to a module
whose open document had a change refused, until that document is opened
again; such an import path has no link. `documentLink/resolve` is not
provided, so every link carries its target, since LSP 3.17 reads a link
without one as a link to resolve later, and links have no tooltip.

## Fail-closed request behavior

A fact request waits while an analysis of its URI, or of a project root that
contains its path, is scheduled or running; that includes a root analysis
that an edit of another file of the root schedules. Pending analyses of other
units do not hold it, although they can run before one it waits for (see
[Performance and verification](#performance-and-verification)). A
`workspace/symbol` request, which has no document, waits while any analysis is
scheduled or running, and no document event makes it stale. A waiting
request starts
no analysis and is answered once those analyses end, from the snapshots they
leave. If an open, change or close of its URI arrives first, the request is
stale and has no result. No response order is promised: a request on another
document can be answered before an earlier one that still waits. `shutdown`
stops pending analysis, so it answers each waiting request with no result
(`[]` for document symbols, document links and workspace symbols) before its
own response; `$/cancelRequest` adds no behavior.

Hover and definition return `null`, and document symbols and document links
return `[]`, for a missing snapshot, a stale request, a refused document, an
omitted partial-project module, a module with an error of its own, a module of
a legacy-flat root, or a URI that receives a root, URI or selected-name alias
conflict diagnostic. A use whose
type is unknown, or whose target belongs to a module without facts, has
neither hover nor definition. An unsupported or ambiguous position has no
hover or definition result. A builtin can have a known hover type but has no
authored definition target; that does not suppress the document's other
symbols. These paths do not publish an editor-only diagnostic, reread the
document, or change diagnostics. Malformed request parameters return JSON-RPC
`-32602` at once, rather than masquerading as an unknown symbol. A string URI
that maps to no filesystem path, such as a `file:` URI that does not parse, is
not malformed: it names a standalone document, so a request on it is answered
like any other, with no result unless that URI is open.

## Formatting

ED.03 revises ED.02 so that `textDocument/formatting` alone parses at request
time, and only its own buffer. The server answers it as soon as it reads the
request and never holds it for a scheduled analysis, although an analysis
already running when it arrives ends before the server reads it (see
[Performance and verification](#performance-and-verification)). It runs
`pietto fmt`'s pure `format_source` on the whole current text of the document
open at the request's URI. It reads no snapshot, disk file, project root or configuration,
starts no analysis, calls no semantic, project or IR code, and writes nothing.
The result is:

- one `TextEdit` when formatting changes the buffer. Its range runs from line
  0, character 0, to the end of the buffer: the line after the last CRLF, CR
  or LF break, at that line's length in UTF-16 code units, where a leading
  U+FEFF counts as one unit of line 0, as the buffer holds it. Its `newText` is
  the formatted source, so the edit gives the bytes that `pietto fmt` prints
  for a file of the buffer's text: it keeps the leading U+FEFF and writes
  every line break as the buffer's first one, CRLF, CR or LF (LF when it has
  none);
- `[]` when the buffer is already formatted;
- `null` when `pietto fmt` would refuse the buffer: a parser error, a retired
  header line among them (PIE-P1000), a buffer over the 1,048,576-byte UTF-8
  size limit (PIE-P1006), or a `FormatRefusedError`, whose formatted source
  would exceed that limit or not keep the buffer's tokens, comments and
  blocks. It is also `null` when the URI is not open;
  for a document whose change was refused, until it is opened again; and for
  a buffer whose last open or change had unpaired UTF-16 surrogates, which the
  server holds as U+FFFD and so could not return as the client wrote them.

A refusal publishes no diagnostic and shows no message; the published
diagnostics and `pietto check` report the parser errors. `FormattingOptions`
are ignored, whatever they hold, because `pietto fmt` has one layout (D75.05):
tab size, spaces, trailing whitespace and final newlines change nothing. A
`textDocument.uri` that is not a string returns JSON-RPC `-32602`. A URI that
maps to no path, such as `untitled:Untitled-1`, formats like any other open
buffer. Formatting depends only on the buffer at its URI, so a file open under
two URIs formats each buffer apart and no root, URI or buffer wins. Range and
on-type formatting are not provided.

## Completion

ED.03 replaces D75.09's "no completion" with completion from a static
vocabulary, and ED.09 adds the identifiers of the open buffer. The server
answers `textDocument/completion` as soon as it reads the request. It never
holds the request for an analysis and reads no snapshot, disk file, project
root, configuration or other document. Its one input besides the vocabulary
is the server's current text of the request's URI, when that URI is open and
its text is not refused; it finds that text's identifiers with one
regular-expression scan and the request's position with one line-break scan,
runs no generated lexer, and parses and analyses nothing. The result is one
`CompletionItem[]`, which LSP reads as a complete list, and the position
changes it only by the word being typed (below). Each item has only a `label`
and a `kind`, in this order:

1. the keywords that accepted source writes, with kind `14` (Keyword);
2. the builtin types of the core catalog, with kind `7` (Class);
3. its scalar functions, with kind `3` (Function);
4. its aggregates, with kind `3` (Function);
5. the identifiers of the open buffer that are not a label of groups 1–4,
   with kind `1` (Text).

Groups 1–4 are the same for every URI for the whole session. Each group is in
code-point order. The keywords are the words of the
generated lexer's literal names, with `True` and `False`, whose lexer rules
each have two spellings and so no literal name. Left out are the words that
no accepted source writes as a keyword, which `pietto check` refuses there
(PIE-P1000): `satisfying`, `semi`, `anti`, `cast`, `null`, `nullable`,
`endpoint` and `via`. The words of the retired header lines are names, so
group 5 offers each one the buffer holds. A soft
keyword is one keyword item, although source may also write it as a name.
The types are the builtin scalar names. The scalar functions are the closed
scalar catalog and its special forms (`coalesce`, `concat`, `now` and the
others). The aggregates are the aggregate family and the group tests `any`
and `all`. A word that is both a keyword and an aggregate (`all`, `any`,
`first` and `last`) is one item of each kind: groups 1–4 deduplicate nothing
by spelling.

The identifiers are the distinct texts of the buffer's `IDENTIFIER` tokens as
the generated lexer reads them: ASCII letters, digits and `_`, starting with a
letter or `_`, outside comments, string literals and numbers, and not a word
that the lexer reads as a keyword (`true` and `false` included). They are
whatever the buffer writes, such as fields, `let` bindings, declarations,
parameters, relation and imported names, connector names such as `postgres`,
and names that resolve to nothing; nothing tells them apart and none is
checked. A word that the lexer reads as a keyword is no identifier even where
source writes it as a name, such as a field named `order`. A word that is
already a label of groups 1–4, such as `Int` or `count`, is not repeated.
Group 5 also leaves out the spelling of the identifier that contains the
request's position or ends at it: the word being typed, which VS Code's
word-based suggestions leave out too. The position counts UTF-16 units on the
buffer's lines, which `\r\n`, `\r` and `\n` end; a character past the end of
its line is the line's end, and a line past the last one leaves nothing out.
A URI that is not open, or whose text the server refused after an incremental
change ([LSP diagnostics v1](lsp-diagnostics-v1.md)), gets groups 1–4 only.

Groups 1–4 offer no window function, no function of the PostgreSQL extension
catalogs, which are not callable (D76.11; a call is PIE-S2103), and no
connector such as `postgres.table`; such a word appears only as an identifier
that the buffer writes. There are no trigger characters, no
`completionItem/resolve`, no use of the request's `context`, and no
`textEdit`, `insertText`, snippet, `detail`, `documentation`, `sortText` or
`filterText`: the client inserts the label and filters and sorts by it. Kinds
`1`, `3`, `7` and `14` belong to the first protocol version, so a client needs
no `completionItemKind` value set for them. A request whose `textDocument.uri`
is not a string, or whose `position` is not two non-negative integers, returns
JSON-RPC `-32602`. Any other request gets the list, also on a URI that maps to
no path, and at a position past the end of its document.

Groups 1–4 change only with the grammar's keywords and the core catalog,
which ED.03 does not change; group 5 changes with the buffer. Context-aware
completion and signature help are not provided; they wait for an
ARCHITECTURE_DECISION after the M1 latency budget.

## Capability and client boundary

`initialize` advertises
`hoverProvider`, `definitionProvider`, `documentSymbolProvider`,
`documentFormattingProvider`, `workspaceSymbolProvider` (`true`),
`documentLinkProvider` (`{"resolveProvider": false}`) and an empty
`completionProvider` alongside
the existing diagnostic capabilities. The existing VS Code LSP client can
consume these standard capabilities; it needs no private-core import, custom
transport, or editor-facts artifact.

Client capabilities govern representation: use a plaintext `MarkupContent`
hover when the client supports it, otherwise a standard language/value
`MarkedString`. Return `DocumentSymbol[]` when hierarchical document symbols
are supported and flat `SymbolInformation[]` otherwise. Keep both projections
in the same source order, use supported symbol kinds, and never mix the two
array formats. Definition uses `Location`, so no location-link capability is
required. Workspace symbols are always `SymbolInformation[]` with a full
`Location`, so no `workspace.symbol.resolveSupport` is required.

No context-aware completion, signature help, completion resolve, references,
code action, range or on-type formatting, symbol or link resolve, model view,
capability matrix, SQL preview change, execution, or workspace mutation is
included.

## Performance and verification

Each successful single-file check or retained project module contributes
one set of facts. Change declarations and shape references are detached
during the existing parse of the selected text, including any valid overlay.
Only the final pass can retain them. A retry discards the preceding pass's
facts and no additional parse or file read is needed. The projection is
bounded by the checked modules' declaration, exact-resolution
and import statement occurrences. Each fact request performs only current-epoch
lookups, and a workspace symbol request one pass over the current snapshots:
zero parse, semantic-analysis, project-check, or IR calls. That pass looks up
each module's URI and owner among the open documents and the roots and matches
each declaration's name once, so it costs
O(modules × (open documents + roots) + declarations); a document link request
makes the same lookup for each of its links. Formatting makes one
`format_source` call on its buffer and no other. Completion builds groups
1–4 once per process, from the lexer's literal names and the core catalog. A
request copies them, scans the request's open buffer once for its identifiers
and once for line breaks to place the position, then sorts the buffer's
distinct identifiers: zero generated-lexer, parse, semantic-analysis,
project-check, or IR calls, in time linear in the vocabulary and the buffer's
length plus that sort. There is no persistent cache.

The server runs one analysis at a time, and always the first pending one in a
fixed order: every root, in `projectRoots` order, before any document checked
as its own file, and those in URI code-point order. A waiting request is
answered once no analysis of its URI, or of a root that contains its path, is
pending, including analyses that later edits of other files of that root
schedule. Until then, pending analyses earlier in that order also run first,
so a request on a document checked as its own file, even one outside every
root, waits while any root is analysed again before its own document is. A
wait has no bound while edits keep an analysis that it waits for, or one
earlier in that order, pending.

The server reads no message while an analysis runs, so any request that
arrives then, formatting and completion included, is answered only after that
analysis ends. Formatting and completion then answer at once; a fact request
also waits for the analyses above.

Tests must cover single-file and cross-module type/from targets; import aliases
and re-exports; stale versions and requests that wait for an analysis; root
and URI aliases; UTF-16 with CRLF and lone CR; partial-project omissions and
modules with errors of their own; overlapping ranges; source ordering; and
proof that each request makes no analysis call. Workspace symbol tests must
cover the order and completeness of every occurrence across roots, modules and
buffers, the query rule, and each document without facts; document link tests
must cover exact targets, URI spellings, statements with several items or one
target, and each suppressed target. Each returned range and target
must come from the exact retained occurrence, not a reconstructed name.
Formatting tests must cover byte equality with `pietto fmt` over the `fmt`
corpus, end positions with a leading U+FEFF, CRLF, lone CR and astral
characters, every refusal path, ignored options, buffers that differ from the
disk, and an answer that no analysis holds.

Completion tests must check the list against an oracle written before the
code: every item is accepted by `pietto check` in its role (a keyword as a
keyword, a type as a type, a function or aggregate as a call), every refused
word has a program that `check` refuses there, and every lexer word and core
catalog entry is offered or refused. They must also show that the scan finds
exactly the generated lexer's `IDENTIFIER` tokens over the oracle corpus and
boundary texts; that a URI that is not open, closed or whose text was refused
gets groups 1–4 alone at every position; that an open buffer gets groups 1–4
and then its identifiers, without the one at the position, which is the only
way the position changes the list, counted in UTF-16 units over `\r\n`, `\r`
and `\n` lines; an answer before a pending analysis ends; `-32602` for
malformed parameters; and no generated-lexer, parse or analysis call.

### Latency measurement (ED.03 M1)

M1 measured the editor latency on 2026-11-10. ED.01 and ED.02 set no budget,
and the earlier ED01 observation, which kept no raw record, is no baseline.
The driver and the raw timings stay in the lane's scratch folder, outside Git.

- **Tree.** The Gate 0 head `ab972f36` (tree `821be1cc`), exported read-only:
  `src` tree `48358767`, `examples` tree `fb7bec97`, `tests/fixtures` tree
  `533db0f3`, `docs/worked-example.md` blob `4e226aa0`. The formatting-request
  figures and the formatting budget below are of `textDocument/formatting`,
  which ED.03 C1 adds to this contract; they ran on the C1 candidate: that
  tree with C1's `src/pietto/_lsp.py` (sha256 `3d3db78a…5608`).
- **Host.** CPython 3.13.13 on Linux x86-64 (WSL2, glibc 2.43, 32 logical
  CPUs), the shared integration host at `nice -n 19`. It was not a quiet host:
  other lanes were active, the one-minute load was 1.2 to 4.7, and a fixed
  10⁷-step reference loop took 0.150 to 0.156 s before and after every series.
  Whether these figures suffice to record the budget, or a quiet host must
  measure again, is the lead's decision at the E-C midpoint.
- **Corpus.** `examples/**/*.pietto` (11 files) and `tests/fixtures/**/*.pietto`
  (33), which together are the `fmt` test corpus; the four `pietto` blocks of
  `docs/worked-example.md`, as `rides.pietto` alone and as the schema-v2
  projects `bikes-project` (one module) and `bikes-modules` (two; the edits
  change `report.pietto`) with the page's `pietto.toml`; and generated layered
  JOIN DAGs. A DAG of depth N is one schema-v2 module `dag.pietto` with a shape
  of two `Int` fields, one source, `q0` reading the source, `q1` reading `q0`,
  and for each i from 2 to N a `query qi` reading `q(i-1)` with `inner join
  q(i-2) on q(i-1).id == q(i-2).id` and selecting two fields, at N = 4, 8, 12,
  14, 16, 18, 20 and 22, also as a single file, and at N = 24 in process only.
- **In process.** The server's own entry points, five repeats (three at N = 20
  and 22, one at 24): a single file's check with its fact projection, which
  is also timed alone; a root's check with its snapshot; `format_source`.
- **End to end.** A real `pietto lsp` over stdio, from writing a message to
  reading its answer: an open or change to the `publishDiagnostics` of that
  version (five changes, three at N ≥ 20, alternating the text with and
  without one trailing comment line); hover, definition, document symbols and
  formatting on an idle server, five each, at the first retained use; a hover
  sent with a change, and a formatting request sent 20 ms after one, five
  each (three for DAGs).

Results, as medians in milliseconds (largest sample in parentheses):

| Measure | Result |
| --- | --- |
| Single-file check with facts | examples 1.3 (9.0); fixtures 2.9 (35.7, `tests/fixtures/*/join_mvp.pietto`, 3.9 KB); `rides.pietto` 27.7; DAG files 5.6 at N = 4 to 26.3 at N = 22 |
| Fact projection alone | at most 0.1 for a file, at most 0.3 for a root snapshot, at every N |
| Root check with snapshot | `bikes-project` 24.0; `bikes-modules` 21.5; DAG N = 4: 15, 8: 26, 12: 61, 14: 120, 16: 291, 18: 790, 20: 2225, 22: 6540, 24: 19009 |
| Change to published diagnostics | examples 1.7 (10.4); fixtures 3.5 (45.1); `rides.pietto` 27.5 (30.3); DAG files 6.6 to 26.6; `bikes-project` 26.1; `bikes-modules` 22.7 (28.3); DAG roots N = 12: 61, 14: 123 (142), 16: 301 (321), 18: 802 (845), 20: 2312 (2368), 22: 6800 (7095) |
| Idle hover, definition, document symbols | 0.1 to 0.2 (0.6) on every input |
| Hover sent with a change | the analysis time: within a few ms of the publication row |
| `format_source` | examples 1.5 (6.1); fixtures 2.5 (26.5); `rides.pietto` 16.4; DAG files 4.6 to 22.1 |
| Idle formatting request | 3.3 to 20.3 (27.2) on the project modules |
| Formatting sent 20 ms after a change | the rest of the running analysis: `bikes-modules` 5.1 (19.6), DAG N = 14: 112, 16: 286, 18: 780, 20: 2252, 22: 6529 |
| Server start | `initialize` round trip 436 to 471; the first root analysis of a session 511 to 629 for roots up to N = 14, imports included |

**Proposed budget.** The lead records the budget as an ARCHITECTURE_DECISION
at the E-C midpoint; this is M1's proposal, with no wall-time test:

- a fact request on a current snapshot answers within 5 ms (seen: 0.6);
- an idle formatting request answers within 50 ms for a buffer of up to 4 KB
  (seen: 27);
- diagnostics follow a change within 100 ms for a single file of the corpus,
  and within 250 ms for its project roots up to N = 14 (seen: 45 and 142);
- a request that waits for, or arrives during, an analysis answers within that
  analysis's budget plus the request's own idle budget (5 ms for a fact
  request, 50 ms for formatting).

**What must come first.** Neither linear JOIN-DAG analysis nor the FD sharing
of PMS-6 must come before an E-C slice. Each new request is a lookup or one
`format_source` call within the budget on every input, and the projection
stays at 0.3 ms or less at N = 24, so C4 adds no analysis cost. Layered JOIN
DAG roots leave the project budget from N = 16 (about 0.3 s), growing about
2.4 to 2.9 times for every two layers, to 6.8 s at 22 and 19 s at 24, where a
single file of 22 layers takes 26 ms. A fact request on such a root, and a
formatting request that arrives during its analysis, waits as long. Linear
JOIN-DAG analysis is therefore a prerequisite for claiming the project budget
beyond 14 layers, not for E-C. This corpus does not isolate PMS-6: its
JOIN-heaviest files check in 36 ms, and the `0.1.8` release-notes figures for
one query of 60 to 120 JOINs (1.6 to 11 s) were not measured again. So, as
for DAG roots beyond 14 layers, the single-file budget is not claimed for such
wide JOIN queries until PMS-6 lands or they are measured again; scheduling
either is an owner item.

## External-reference review

The reviewed source is Microsoft's LSP 3.17 specification:
[hover](https://raw.githubusercontent.com/microsoft/language-server-protocol/gh-pages/_specifications/lsp/3.17/language/hover.md),
[definition](https://raw.githubusercontent.com/microsoft/language-server-protocol/gh-pages/_specifications/lsp/3.17/language/definition.md), and
[document symbols](https://raw.githubusercontent.com/microsoft/language-server-protocol/gh-pages/_specifications/lsp/3.17/language/documentSymbol.md).

| Field | Review |
| --- | --- |
| Snapshot/date | LSP 3.17 source, reviewed 2026-11-08. |
| Problem/constraints | Supply three editor features through the existing LSP connection. |
| Semantic/identity model | Protocol ranges and locations carry Pietto-owned identity; they do not establish binding. |
| Layering/dependency direction | Core facts feed protocol responses; the extension consumes them. |
| Algorithms/data structures/complexity | The protocol selects no analysis algorithm; this proposal uses bounded ephemeral facts. |
| Interface/version/capability model | Standard responses and client capability negotiation; Pietto features remain alpha. |
| Testing/operational lifecycle | Test response variants, ranges, stale epochs and empty results through the public session. |
| Pitfalls/migration costs | Rich symbols and hover content require capability handling; full spans have less precise selection. |
| Disposition | Reuse the existing standard wire messages. |
| WHAT_NOT_TO_COPY | No inferred bindings, new artifact, client-side semantic resolver or persistent cache. |
| Pietto owner affected | Semantic projection, project editor analysis and LSP server. |

The C1 and C2 records below read, on 2026-11-10, the LSP 3.17 specification page
at 16:57:23Z and, for comparison, the LSP 3.18 page at 16:58:14Z (the site
now marks 3.18 current and 3.17 previous; the route pins 3.17), the VS Code
documentation at 16:58:41Z, and the VS Code 1.145.2 source at 17:01:26Z
(UTC). The pages were read as text converted from their HTML, so their layout
and images were not checked. VS Code source describes one version and
promises nothing. The workspace symbol and document link records also keep
the earlier offline read of `vscode-languageclient` 9.0.1, as installed with
the Pietto extension at `e61444f`. The C5 completion record read the LSP
3.17 page again, in the same way, on 2026-11-12 at 07:07:16Z.

Formatting (ED.03 C1):

| Field | Review |
| --- | --- |
| Snapshot/date | [LSP 3.17 `textDocument/formatting`](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#textDocument_formatting), with the base protocol's rule for a `null` result, read 2026-11-10T16:57:23Z; the 3.18 page keeps the same result type. |
| Problem/constraints | Return `pietto fmt`'s layout of the open buffer through the existing connection, without an analysis, a disk read or a write. |
| Semantic/identity model | The request names a document by URI and carries `FormattingOptions`: `tabSize`, `insertSpaces`, the optional `trimTrailingWhitespace`, `insertFinalNewline` and `trimFinalNewlines`, and other keys. The result, `TextEdit[] \| null`, describes the modification to the document. A `null` result signals a successful request, and the section gives `null` and `[]` no different meaning: both mean no change. It fixes no result for a buffer that cannot be formatted. |
| Layering/dependency direction | `format_source` owns the layout; the server wraps its output as one edit of the buffer; the client applies it. |
| Algorithms/data structures/complexity | The protocol fixes none; one `format_source` call, O(source) under the size limit. |
| Interface/version/capability model | `documentFormattingProvider` is a boolean or `DocumentFormattingOptions`, and the request has no partial result; Pietto advertises `true`. The specification does not say how a server treats `insertSpaces: false` or the other options, so ignoring them, as one spaces-only layout requires (D75.05), is the server's choice. |
| Testing/operational lifecycle | Byte equality with `pietto fmt`, UTF-16 end positions, each refusal path, ignored options and no analysis call, through the public session. |
| Pitfalls/migration costs | A client cannot tell a refusal (`null`) from a formatted buffer (`[]`), so a refusal reaches the user only through the published diagnostics; telling them apart would need an error response or another channel. |
| Disposition | Keep one whole-document edit, `[]` or `null`, ignored options, and no range or on-type formatting. |
| WHAT_NOT_TO_COPY | No layout taken from the client's options, no error response for a refusal, no partial result. |
| Pietto owner affected | LSP server; `source_format.py` is unchanged. |

VS Code format on save (ED.03 C1):

| Field | Review |
| --- | --- |
| Snapshot/date | The VS Code [Formatting](https://code.visualstudio.com/docs/editing/codebasics#_formatting) documentation, page dated 11/4/2026, read 2026-11-10T16:58:41Z; for what it leaves out, the VS Code 1.145.2 source [`format.ts`](https://github.com/microsoft/vscode/blob/1.145.2/src/vs/editor/contrib/format/browser/format.ts) and its format-on-save setting and save participant, read 2026-11-10T17:01:26Z. |
| Problem/constraints | Know what a VS Code user gets from formatting and saving a `.pietto` file through the published extension's standard client. |
| Semantic/identity model | The documentation names Format Document and Format Selection, says that formatting on type, save and paste is off by default, and describes `editor.formatOnSave` as "Format a file on save."; format on paste needs a formatter of a selection or range. In the 1.145.2 source the setting can be set per language, `editor.formatOnSaveMode` defaults to `file`, which formats the whole document, `modifications` needs range formatting and source control, and an automatic save does not format. |
| Layering/dependency direction | VS Code decides when to ask and applies the edits; the server answers every formatting request alike, whichever action sent it. |
| Algorithms/data structures/complexity | In the 1.145.2 source VS Code first makes the edits more minimal; a missing or empty result applies nothing, and on the API path the next formatter is asked. |
| Interface/version/capability model | The user turns `editor.formatOnSave` on, for every file or for Pietto alone; Format Document and an explicit save in `file` mode ask for whole-document formatting. Format Selection, format on paste and `modifications` mode need range formatting, which Pietto does not provide. |
| Testing/operational lifecycle | The route's connected VS Code check (the 1.145.2 test host, the extension at `e61444f` and `vscode-languageclient` 9.0.1, on Linux/WSL) observed it for EB1: `vscode.executeFormatDocumentProvider` returned edits, minimized by VS Code, that give the `pietto fmt` bytes and that other `FormattingOptions` do not change, and no result (`undefined`) for a formatted buffer (`[]` on the wire) or a refused one (`null`); with `[pietto]` `editor.formatOnSave` on, `workbench.action.files.save` wrote exactly the `pietto fmt` bytes. The check did not run the Format Document command itself or an automatic save. |
| Pitfalls/migration costs | A missing and an empty result behave alike in 1.145.2, so the refusal paths cannot be seen in the editor, and the EB1 check saw the client pass both on as no result. Neither the documentation nor this snapshot states a time limit for formatting on save, so whether a request answered only after a long running analysis misses a save (route risk 1) is still pending. The source may change in any release. |
| Disposition | No server change: whole-document formatting serves Format Document and format on save in `file` mode, and range formatting stays out of scope. |
| WHAT_NOT_TO_COPY | No reliance on VS Code's edit minimizing, its fallback to another formatter, or a save-time limit. |
| Pietto owner affected | LSP server and `docs/editor-lsp.md`; the extension repository is unchanged. |

Workspace symbols (ED.03 C2):

| Field | Review |
| --- | --- |
| Snapshot/date | [LSP 3.17 `workspace/symbol` and `workspaceSymbol/resolve`](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#workspace_symbol), read 2026-11-10T16:57:23Z, with the [LSP 3.18 section](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.18/specification/#workspace_symbol), read 16:58:14Z; `vscode-languageclient` 9.0.1 as installed, read 2026-11-10. |
| Problem/constraints | List the analysed declarations of every root and open document through the existing connection, with no index, cache or winner. |
| Semantic/identity model | In 3.17 `query` is "A query string to filter symbols by. Clients may send an empty string here to request all symbols."; no match rule and no order are fixed. 3.18 adds that the query should be read in a relaxed way, as editors apply their own highlighting and scoring, with the rule of thumb of a case-insensitive match of its characters in order and no prefix, substring or similar strict match: advice, not a requirement. Each item is one retained declaration occurrence under its document's URI. |
| Layering/dependency direction | Retained declarations feed the response; the editor filters, ranks and shows it. |
| Algorithms/data structures/complexity | The protocol fixes none. Pietto scans the current snapshots once, looking up each module's URI and owner among the open documents and the roots, O(modules × (open documents + roots) + declarations), with the ordered, ASCII case-insensitive subsequence rule, which is 3.18's rule of thumb for ASCII names. |
| Interface/version/capability model | `workspaceSymbolProvider` is a boolean or `WorkspaceSymbolOptions` with an optional `resolveProvider`. The result is `SymbolInformation[] \| WorkspaceSymbol[] \| null`, and the specification recommends `WorkspaceSymbol`, whose `location` may hold only a `uri` for a client with `workspace.symbol.resolveSupport`; a `SymbolInformation` location is a full `Location`. Pietto's items, a `name`, a `kind` and a full `location`, have the shape of both, so they need no client capability and no resolve. 3.18 names the bare form `LocationUriOnly` and keeps the wire shape. `vscode-languageclient` 9.0.1 sends `workspaceSymbol/resolve` only when the server's options set `resolveProvider`. |
| Testing/operational lifecycle | Order, completeness, the query rule, waits, URI spellings and each suppression, through the public session. |
| Pitfalls/migration costs | A match stricter than the editor's own, such as a prefix or substring match, hides symbols that the editor would rank; Unicode case folding of the query would tie the result to a Unicode version. |
| Disposition | Keep full locations, no resolve, the fixed analysis order and the ordered, ASCII case-insensitive subsequence rule. |
| WHAT_NOT_TO_COPY | No server-side ranking, prefix or substring match, Unicode case folding, name index, cache or resolve round trip. |
| Pietto owner affected | LSP server and project editor analysis. |

Document links (ED.03 C2):

| Field | Review |
| --- | --- |
| Snapshot/date | [LSP 3.17 `textDocument/documentLink` and `documentLink/resolve`](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#textDocument_documentLink), read 2026-11-10T16:57:23Z; the 3.18 page keeps `target?: URI`; `vscode-languageclient` 9.0.1 as installed, read 2026-11-10. |
| Problem/constraints | Follow an import path to the module that the same analysis resolved, through the existing connection, without building a path from the import string. |
| Semantic/identity model | A `DocumentLink` has a required `range`, an optional `target` URI ("The uri this link points to. If missing a resolve request is sent later."), a `tooltip` for a client with `tooltipSupport`, and `data`. The target may be any URI, a non-workspace one included; the specification sets no other condition on it, so the module graph's exact resolution decides it. |
| Layering/dependency direction | The module graph's import resolution feeds the response; the editor shows and follows the link. |
| Algorithms/data structures/complexity | The protocol fixes none. One link per resolved import statement, projected with the analysis and answered by lookup, with each target's URI and owner looked up among the open documents and the roots. |
| Interface/version/capability model | `documentLinkProvider` is `DocumentLinkOptions`, not a boolean, with an optional `resolveProvider`; the result is `DocumentLink[] \| null`. The specification does not say what a link without a target means when the server has no resolve provider, so a server without resolve gives every target; Pietto advertises `{"resolveProvider": false}`. `vscode-languageclient` 9.0.1 sends `documentLink/resolve` only when `resolveProvider` is set. |
| Testing/operational lifecycle | Exact ranges and targets, URI spellings, statements with several items or one target, and each suppressed target, through the public session. |
| Pitfalls/migration costs | A link built from the import string would name files that the analysis never resolved; as a target may be any URI, the server alone keeps it to a selected module. |
| Disposition | Keep one link per resolved statement, its target always given, no tooltip and no resolve; a target needs no facts of its own. |
| WHAT_NOT_TO_COPY | No path built from an import string, link outside the analysis, tooltip or resolve round trip. |
| Pietto owner affected | LSP server, `_editor_facts.py` and `_project_editor_facts`. |

Completion (ED.03 C5):

| Field | Review |
| --- | --- |
| Snapshot/date | [LSP 3.17 `textDocument/completion` and `completionItem/resolve`](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/#textDocument_completion), with `CompletionItem`, `CompletionItemKind` and `CompletionList.isIncomplete`, read 2026-11-12T07:07:16Z as text converted from the page's HTML. |
| Problem/constraints | Offer the fixed Pietto vocabulary and the open buffer's identifiers (ED.09) through the existing LSP connection, with no analysis at request time. |
| Semantic/identity model | The request carries a document URI and a position, and a `context` only when the client supports it. A `CompletionItem[]` result "is interpreted to be complete", the same as a `CompletionList` with `isIncomplete: false`. An item's `label` is inserted, sorted and filtered on when `insertText`, `sortText` and `filterText` are omitted, and by default the client filters and sorts. An item of groups 1–4 names a keyword or a core catalog entry; an item of group 5 is a word that the open buffer writes, which nothing resolves. No item names a binding or establishes a reference or type. |
| Layering/dependency direction | The lexer's literal names and the core catalog feed a private vocabulary module, which also scans the open buffer for identifiers; the server projects the list; the extension consumes it. |
| Algorithms/data structures/complexity | The protocol fixes none. One precomputed tuple for groups 1–4, copied per request; one regular-expression scan of the open buffer, whose distinct identifiers are sorted by code point, and one line-break scan that places the position; no index, prefix filter or ranking. |
| Interface/version/capability model | `completionProvider` is `CompletionOptions`: its `triggerCharacters` are characters beyond the client's defaults (typically letters), and identifier characters need not be listed; `resolveProvider` is optional. Pietto advertises `{}`: no trigger or commit characters and no resolve. The result is `CompletionItem[]`, with no `itemDefaults` or `labelDetails` (3.17). A client without a `completionItemKind` value set supports the kinds from `Text` (1) to `Reference` (18) of the first protocol version, which hold Pietto's `1`, `3`, `7` and `14`. |
| Testing/operational lifecycle | Test the list against the prewritten oracle and the scan against the generated lexer's `IDENTIFIER` tokens; test the word at the position, UTF-16 positions and line ends, URIs, closed and refused documents, malformed parameters, answer order and call counts through the public session. |
| Pitfalls/migration costs | A client sorts and filters by label, so the server's order is not shown; a word that is a keyword and an aggregate appears twice; context-aware completion would need new facts. A client may filter a complete list as typing goes on without asking again, so group 5 holds the buffer's identifiers when the request was read. On 2026-11-11 a VS Code 1.145.2 development host with default settings and one open file observed that groups 1–4 alone removed the editor's word-based suggestions in a `.pietto` file, while the extension's snippets stayed: the start of a field, `let` or relation name of the open file had "No suggestions."; with group 5 those names came back, and only once the word being typed was left out did accepting the first suggestion complete it, since the typed prefix otherwise ranked first. Why VS Code leaves out its word-based suggestions was inferred from its 1.145.2 source, not observed. That host ran the local extension candidate `fc6da92f`, whose `LanguageClient` registration (document selector, no middleware) equals the pinned `e61444f`; EB2's connected check repeats it on `e61444f`. Words of other open documents, which VS Code's word-based suggestions can offer, are not offered. |
| Disposition | Reuse the standard request and result shapes; add the open buffer's identifiers (ED.09). |
| WHAT_NOT_TO_COPY | No incomplete list, text edit, item defaults, commit characters, snippets or resolve round trips; no position-dependent guess beyond leaving out the word being typed, client-side semantic filtering or cached analysis. |
| Pietto owner affected | LSP server and the private completion vocabulary. |
