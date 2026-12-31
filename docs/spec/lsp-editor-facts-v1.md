# LSP editor facts v1 — implementation contract

ED.02 approves the standard-LSP, ephemeral-snapshot direction for the selected
editor work: hover, go-to-definition and document symbols. ED.03 adds
[workspace symbols and document links](#workspace-symbols-and-document-links),
which read the same snapshots, [formatting](#formatting) of the open
buffer, which reads none, and [completion](#completion) of the names that the
place can read, a static vocabulary and, under ED.09, the open buffer's
identifiers.
[Contract help](#contract-help) adds a code action that drafts a source's
emission contract entry, and the columns of a catalog snapshot in a source's
hover, and [number fixes](#number-fixes) code actions that repair a diagnostic. This
alpha contract is implemented by `pietto lsp`. It adds no CLI command, JSON
artifact, or post-alpha compatibility promise. [LSP diagnostics
v1](lsp-diagnostics-v1.md) continues to specify the diagnostic protocol.

## Stability

From the freeze release `0.2.3` the surfaces of this contract stay alpha:
[formatting](#formatting) of the open buffer, document symbols,
[workspace symbols and links on import paths](#workspace-symbols-and-document-links),
[completion](#completion), and the [hover and definition facts](#first-facts).
The [source fields of outputs, their references and the premises of tables and
queries](#column-lineage), [contract help](#contract-help), the
[digits of `Decimal` results](#digits-of-decimal-results) and [number
fixes](#number-fixes) and the [optional editor features](#optional-editor-features)
are alpha too.
A `0.2.x` release may change the capabilities that `initialize` advertises for
them, what completion offers, the text of a hover, the details of a
symbol, and which code actions there are and their titles. Formatting always follows `pietto fmt`: its edit gives the bytes that
`pietto fmt` prints for a file of the buffer's text. The protocol that carries
these requests is frozen with
[LSP diagnostics v1](lsp-diagnostics-v1.md#stability).

## Boundary

The server keeps one immutable, in-process snapshot for an analysis
of one current document or project epoch. It answers the standard LSP
`textDocument/hover`, `textDocument/definition`, `textDocument/references`,
`textDocument/documentSymbol`, `textDocument/documentLink` and
`workspace/symbol` requests, the fact requests, only from such snapshots and,
for hover and definition, from the [last
facts](#last-facts-of-an-open-document) of an open document. The
fact requests do not parse, analyze, check a project, build IR,
read disk, select a root, or fall back to a name lookup, with one exception:
a hover of a source also reads the catalog snapshot that the project names.
That hover and the code action of a source are the [contract
help](#contract-help), whose section says what they read. Formatting, the one
request that parses, parses only its own buffer. Completion parses and
analyzes nothing and reads no disk file: it reads the request's open buffer as
words and lines, and what those words name in the last facts that the server
[kept](#last-facts-of-an-open-document) for it.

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
newer analysis epoch; for an open document its last facts stay, as [below](#last-facts-of-an-open-document).
A failed or omitted module, or one with an error of its
own, produces no facts. Any other module keeps its facts from that pass,
except a type use whose canonical type is unknown, as when an alias base or an
imported name is unknown, ambiguous, blocked or cyclic. A use whose target
belongs to a module without facts has neither hover nor definition. The server
does not replace an ambiguous overlay with disk text.

There is no filesystem watcher or configuration-update method in this version.
Closed project files belong to the most recent observed root epoch; document
notifications trigger reanalysis. Requests do not inspect disk to detect an
otherwise unobserved external edit of a source. No document event reports a
change of a contract or a catalog snapshot on the disk, so [contract
help](#contract-help) reads both when it is asked.

The projection preserves every retained exact occurrence and its source
order. It must not deduplicate uses by spelling, canonical name, type, path,
or target. Each use is one word of the source, and no two uses share a
place. A lookup whose identity is absent returns no result.

Returned locations retain the unique open URI spelling for their document;
closed project targets use their filesystem URI. A canonical path must not
replace the URI of an unsaved buffer. Conflicting selected names suppress
both that document's facts and uses that would navigate to it. Facts follow
the unit whose analysis produces the document's diagnostics: a URI that
receives the URI-alias conflict diagnostic has no facts, and no use navigates
to its path. A URI whose document is checked as its own file, with
diagnostics of its own, answers from its own buffer, and a target in that
buffer is returned under that URI, never under another spelling of its path.

### Last facts of an open document

For each open document the server keeps the facts of the last analysis that
found no error in it, with the text that the analysis read, until the document
is opened or closed. Hover and definition answer from them where the current
snapshot names nothing at the position, as in a document that does not check;
[completion](#completion) always reads them. The answer is that of the older
text, at the place where the word stands now, and only while everything that it
was read through stands as well:

- the word at the position must be a word of the older text that no edit since
  then touched. A word that was typed or changed has no answer. One change of
  the document counts as one edit, from the first character that differs to the
  last;
- each statement that the answer rests on must stand as the older text writes
  it, in the declaration or body where it stood. For a column these are the name
  before its dot, every `from`, `join`, `capture` and set operation of its body,
  the `let` or `for` that names one of these rows, and the declarations of the
  relations behind them, of their shapes, types and functions, in every module
  that an import leads to; for a `let` or an output also the statement that
  computes it, with what that one reads; for a column of a `change` the
  statements of the block that name its table, up to its own and in their
  order, each with its lines for that column. A name without a dot can be a
  column of any row that a `for` of its statement names, and those whose
  parentheses hold it count in their order. A row of `group`, where no relation
  or `let` of one has that name, has the columns of the body's input;
- the order of the JOINs counts, in the body and in each relation behind it,
  since a `right` or `full` join and an `inner join` change the columns
  before them. In a JOIN and in a `where` before one, only the JOINs above it
  count. A set operation pairs the columns of its sides by their place, so each
  of them counts, in its order, as do the members of an enum;
- a new statement that introduces one of these names, a new `right` or `full`
  join, and a new column where the hover lists the columns count as changes
  too;
- a filter does not count (`where`, `having`, `qualify`, `order by`, `limit`,
  `ensure` and the `on` of a JOIN), but for the `on` of an `inner join` that
  compares the column, which is never None behind it, and for the hover at a
  relation's own name, whose premises come from it. The statements are found by
  their names, so an edit of another statement with such a name can take an
  answer away;
- of a [model](#models) the items count that the word's names lead to, each as it is written, and a new item
  with such a name; the hover of a path rests on the keys of both relations too. The hover of a
  measure is its first line alone, for a query computes it by all that it reads, and in a file or project with a model
  no hover has a `reads:` line;
- a definition in the same document leads to where that declaration stands now,
  and there is none once an edit touched its beginning, up to its name, or gave
  the declaration or a relation `let` around it another name, or put the word
  and the place, which one of these held, in two;
- a definition in another module leads to the line of the declaration as the
  module reads now: its open document, else the file as the last analysis read
  it. There is none if the line lies between the first and the last line of that
  text that changed, or if the declaration or a relation `let` around it has
  another name there.

A document that reads a module with an error of its own has facts without the
names from there. Such facts do not replace earlier ones that had them all.
References, symbols, links and code actions read only a current snapshot.

## First facts

Every name that the analysis resolves is one use: the word that writes it, with
a hover and, where something in the sources introduced it, a definition. The
analysis resolves it once, for the [column lineage](#column-lineage), which
walks every clause of every relation; the uses are what that walk found, and no
second lookup by name takes part. This holds in a single file and in a module
of a project alike, for imported names across modules, and for the `let` and
`def` bodies as the author wrote them.

| Name | Where it is a use | Hover | Definition |
| --- | --- | --- | --- |
| Column | each read in `let`, `select`, `where`, a JOIN condition, a relationship call, `group by`, `having`, a window, `qualify`, `order by`, a nested result, an `any`, `all` or `in` over a relation, an aggregate over one, and a `constraint` or `derive` body | `field NAME: TYPE`, with ` \| None` where the value can be missing there, as after a `left join`, and ` (nullability unknown)` where the check does not tell | the shape field, or the output of the table, query or relation `let` that is read. A column that a clause introduces, such as the element of an `unnest`, leads to that clause, and the built-in columns of a recursive walk to its `let` |
| `self` | each read in an `ensure` | `self: TYPE` | the field or the `type` that the rule is written at |
| Output | an alias, or the column that a `select` item names | `output NAME: TYPE`, or the hover of the column it names, and the [`reads:` line](#column-lineage) | the alias itself, or the column |
| Value `let` | its name and each read | `let NAME: TYPE`, the type of its value, with ` \| None` where it is a key that a [total](../language.md#subtotals-and-totals) leaves out | the `let` |
| Relation | a source, table, query or relation `let` by its name, after `from`, `join`, `in` and in a set operation too | `source NAME`, `table NAME`, `query NAME` or `let NAME`, a line `NAME: TYPE` for each column, and at the relation's own name its [`premises:` line](#column-lineage) | its declaration |
| Row name | a name for a relation's rows, of `let c = customers`, `for c in customers` or an `unnest`, and each read of it before a dot too; rows without a name of their own are read by the relation's | `row NAME of RELATION` and the columns, or `row NAME` for the rows of a list or a table function | the `let` or `for` that introduced the name |
| Parameter | of a `def`, `constraint`, `derive`, `query` or relationship | `parameter NAME: TYPE`; a relationship's is `row NAME of shape SHAPE` with its columns | the parameter |
| Function of the file | a `def`, `constraint` or `derive`, at its name and each call | its signature, `def NAME(PARAMETER: TYPE, ...) -> TYPE` | its declaration |
| Window | a named window and each use of it | `window NAME` | its declaration |
| Relationship | its name and each call | `relationship NAME(ROW: SHAPE, ...)` | its declaration |
| Built-in function | each call: aggregates, window functions, special forms, conversions such as `Text(n)` and connectors such as `postgres.table` too | the signatures and the sentence of the [function table](../language.md#function-table) | none |
| Type | a shape, type alias, enum or built-in type wherever a type stands | `shape NAME` with its fields, `type NAME = TYPE`, `enum NAME: MEMBER, ...` or `builtin NAME` | its declaration; none for a built-in type |
| Enum member | its declaration, and `Status.paid` in a rule of a shape | `member NAME of enum ENUM` | the member in its enum |
| Rule of a shape | the name of a `unique(...)`, `index(...)` or `check(...)` | `key NAME(FIELD, ...)`, `index NAME(FIELD, ...)` or `check NAME` | the rule |
| Constant | its name and each read | `constant NAME: TYPE = VALUE` | its declaration |
| Model | `model NAME:`, and the name in an import or export | [`model NAME: RELATION; keys ...`](#models) and a line for each member | its declaration |
| Path, dimension and measure | the item of a model, and each read of it in a model or a query: every step before the last dot of `customer.nation.n_name`, and the path after the `in` of an `any(...)` | [`path NAME: ...`, `dimension NAME: TYPE = EXPRESSION`, `measure NAME: TYPE = EXPRESSION`](#models) | the item in its model |
| Import and export | each imported or exported name and the name after `as`, in a project module | the hover of what it names | the declaration in its own module, through every re-export |
| Check and change | the name of the block | `check NAME`, `change NAME` | the block |
| Table and column of a `change` | each statement's table and its columns | `table NAME`, `column NAME: TYPE` as the statements before it leave them | the `create table`, `add column` or `rename column` of the block that introduced it, or the shape's field; none when the block does not create it |

A word without such a meaning has no hover and no definition, but for the
operators of [`Decimal` results](#digits-of-decimal-results): a keyword, a
literal, a type's options such as `encoding = utf8`, an annotation such as
`@pii`, and a name that the analysis did not resolve. A
single file resolves no import (PIE-S2708 warns at each one), so an imported
name has none there. A use whose declaration belongs to a module without facts
has neither hover nor definition.

The project target is valid only when its declaration occurrence belongs to a
module with facts in the same selected-root analysis. A bare module path,
name, import alias, re-export, field, let, parameter, or same-spelling
declaration is never used to choose a replacement target.

A type in a hover is the one that the checker found for the value at that
place, written as in a source, with an alias followed by its meaning:
`Money (Decimal(15, 2))`. What the checker knows of None follows it, here, in
a relation's columns and in the `detail` of a completion item alike: nothing
where the value is never missing, ` | None` where it can be, and
` (nullability unknown)` where the check does not tell, as for `matches(x, "a")`: the
`nullability=unknown` of `explain`. Hover does not
infer a type from a name or emit a partial approximation: a name whose type
the snapshot does not hold shows its title alone. Definition returns one
standard `Location`, the declaration's full span, or the word itself for a name
that a clause introduces, only for a retained exact target; otherwise it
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

### Models

The hovers of a [model](../language.md#models-paths-and-measures) and its items show what
[`pietto describe`](semantic-catalog-v1.md) lists, from the same analysis:

| Name | Hover |
| --- | --- |
| Model | `model orders: source orders (models/sources.pietto); keys order_key(o_orderkey)`, then a line `NAME: ...` for each member, in the order of the model: `path to source customer`, `dimension TYPE` or `measure TYPE`. A single file names no module |
| Path to one row | `path customer: source customer, at most one per orders row (customer_key(c_custkey)); optional, its fields may be None`: the key of the target that its condition fills |
| Path to many rows | `path lines: source lineitem, many per orders row (no key of lineitem matched)`, and `; each lineitem row has at most one orders row (order_key(o_orderkey))` where the condition fills a key of the model's relation |
| Dimension | `dimension order_month: Date = date_trunc("month", o_orderdate)`. Where a query reads it, its type is that at the place: `Date \| None` over a path |
| Measure | `measure order_total: Decimal(34, 2) = sum(o_totalprice)`, with the same type wherever it is read |

Where a query reads a measure, these lines follow, which say what the member
[`measures`](project-cli-json-v2.md#measures) of the JSON of `emit-sql` says:

- `counted once per lineitem row reached from orders through lines`: the relation whose rows the
  aggregates of the measure count, and the input and path that lead there; one of several
  relations names each;
- `computed from ROWS, grouped by KEYS (STRATEGY, branch N)`: the rows of the query (`direct`), those that
  reach the measure's relation (`grain`), or those of the relation in each group by a key (`distinct_keys`);
  `computed from several branches` where the measure takes values of several;
- `not additive: grouped by l_shipmode, one orders row can fall in several groups` where the groups do not add up to
  the whole, `one orders or lineitem row` for a measure over both, which is also so of the keys that `rollup`, `cube` or
  `grouping sets` leaves out of a total; else `additive` for a measure that is one `sum` or `count` in a query with `group by`.
  The `not additive` line is also there for a measure grouped by the very key that its path compares, as `customer.customer_count`
  beside `group by customer_id`, although these groups add up;
- `total over all rows that where keeps`, or `total over the rows with the group's KEYS`, where the measure stands in a
  [total](../language.md#totals-and-shares), whose keys and branches the lines above name. A measure that takes a total itself has
  these lines for its value in the group and again for that of the total.

While a model of the project has an error, the check gives no facts of any model: a model and a path in the other
modules then show their names alone, a dimension and a measure `member NAME of model MODEL: TYPE`, and completion offers
the members that the last good analysis knew.

## Column lineage

The analysis that produces the diagnostics also builds the
[column lineage](lineage-v1.md) of each table and query of the modules that
keep their facts, from the scripts as the author wrote them, and the snapshot
keeps from it four detached facts.

**Hover.** The hover of an output's name ends
with the line `reads: FIELD, ...`, the source fields of the output's `values`
in their order, each once, `SOURCE.FIELD` or, for a source of another module,
`module/SOURCE.FIELD`, as the lineage's text form writes a leaf. An output
whose values reach no source field, and one of a VALUES
body, a set operation or a relation `let`, has no line. A read whose origin
lineage cannot name ([`unknown`](lineage-v1.md#reads)) adds nothing to it.

The hover of a table's or query's own name, in its declaration, ends with the line
`premises: RULE (PROOF, ...); ...`, the relation's
[premises](lineage-v1.md#premises) as the text form of `explain --lineage`
writes them. A relation without a premise has no such
line, and none has one while the project has an error that ends its check
before the proofs.

**References.** `textDocument/references` answers with `Location[]` for the
source fields that the innermost place at the position names: a field of a
shape names it in every source of that shape, of whatever module, and an
authored read of a source's field names that one field. Another position, an
alias or a `let` name among them, names none and has `[]`. The result holds
each place of the same snapshot where a value or a row role of a table or
query reaches one of the fields: the `location` of the readers that
`explain --lineage --uses SOURCE.FIELD` lists, each once, in one order: the
modules in the order `pietto check --project` selects them, each in source
order. A reader is thus the place in the table's or query's own text, also
when the path to the field goes through an upstream relation, and a read
inside a `let` is listed at each read of the `let`. What a member
of a model or the `on` of a path reads stands in the module that declares the model. With
`context.includeDeclaration` the shape fields that declare the fields come
first in their module. `context.includeDeclaration` must be a Boolean;
otherwise the request gets JSON-RPC `-32602`.

**Limits.** A module without facts has no lineage, and neither has a table or
query of another module that reads one of its; every other one keeps its own.
An error that the check finds inside a `check` block takes only the facts of its
own module: the tables and queries that import from it keep their lineage. The
name of an output without an alias is a use of what it reads, though, so where that
stands in such a module, its hover is missing and the `reads:` line with it, while
an alias keeps both. A module with a syntax error, in a `check` block or elsewhere,
takes those tables and queries with it. The reads of a `check` block are no readers,
here as in `--uses`.
A module that the snapshot holds but that has no URI of its own (the rule for
returned locations above) lists nothing.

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
(`[]` for references, document symbols, document links and workspace symbols)
before its own response; `$/cancelRequest` adds no behavior.

Hover and definition return `null`, and references, document symbols and
document links return `[]`, for a missing snapshot, a stale request, a refused
document, an omitted partial-project module, a module with an error of its own, a module of
a legacy-flat root, or a URI that receives a root, URI or selected-name alias
conflict diagnostic. A use whose
type is unknown, or whose target belongs to a module without facts, has
neither hover nor definition. An unsupported or ambiguous position has no
hover or definition result. Hover and definition then read the
[last facts](#last-facts-of-an-open-document) of an open document, but for a
stale request, a refused document and a URI with such a conflict. A builtin can have a known hover type but has no
authored definition target; that does not suppress the document's other
symbols. A code action request waits as a fact request does and returns `[]`
in each of these cases, but for the [number fixes](#number-fixes) of a document
whose facts are missing for its errors, and wherever neither they nor [contract
help](#contract-help) have anything to offer. These paths do not publish an editor-only diagnostic, reread
the document, or change diagnostics. Malformed request parameters return JSON-RPC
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
vocabulary, ED.09 adds the identifiers of the open buffer, and from `0.2.9`
the names that the place can read come first. The server
answers `textDocument/completion` as soon as it reads the request. It never
holds the request for an analysis and reads no disk file, project
root, configuration or other document. Its inputs besides the vocabulary
are the server's current text of the request's URI, when that URI is open and
its text is not refused, and the
[last facts](#last-facts-of-an-open-document) of that document. It
runs no generated lexer, and parses and analyses nothing. The result is one
`CompletionItem[]`, which LSP reads as a complete list. Each item has a
`label` and a `kind`, in this order:

0. [the names that the place can read](#names-of-the-place), with a `detail`
   and a `sortText`;
1. the keywords that accepted source writes, `model` among them, with kind `14` (Keyword);
2. the builtin types of the core catalog, with kind `7` (Class);
3. its scalar functions, with kind `3` (Function);
4. its aggregates and `total`, the function of measures, with kind `3` (Function);
5. the identifiers of the open buffer that are not a label of groups 0–4,
   with kind `1` (Text).

### Names of the place

The server reads the open buffer as words and indentation, so the statement
that is being typed need not parse and a misspelled word hides nothing: a
relation that nobody knows after `from` or `join` counts as the one that stood
at that place of the body in the last facts' text. It
finds the declaration and the body that hold the position, the relations that
the body reads (`from`, each `join`, a `capture`), its `let` names, and the
rows that the statement names with `for NAME in`, of which one of `group` has
the columns of the body's input, unless a relation or a `let` that gives a
relation a name is named `group`. Such a `let` stands for that relation; a
shape, or a `let` of a value, with the name of a relation hides none. What a
relation, an imported name or a parameter is, its columns and their types come
from the last facts. A document that never checked has none, and gets groups 1–5, or
group 5 alone after a dot.

| Position | Offered |
| --- | --- |
| in a body | the columns of its inputs, kind `5` (Field), `detail` the type: after a `left`, `right` or `full` join with `None`. A name that two inputs have, and each name of a captured row, is offered as `ROW.NAME`. Then the [members](#members-of-models) of their models, the names of the rows, the `let` names with their types, the parameters, the relation `let`s, and the relations, functions, relationships and constants of the module, its imports included |
| in the `having`, `qualify`, `order by` or `ensure` of a body | before these the outputs of its `select`, kind `5`, as the buffer writes them, each with the type that the last facts hold for the relation's column of that name; a check block has none. A set operation and `values` have the columns of the relation |
| after `from`, `join`, `in`, `scalar`, `collect` or `exists` in a body, and in a `union`, `intersect` or `except` line | only the relations, each with its `detail`, but for the one that is being written; after `for NAME in` before them the paths of the models of the inputs, and after `join` the rows of each `unnest` that stands above in the same body and that no other JOIN reads |
| after `ROW.`, `ROW.PATH.` or `PATH.` | the columns of that input, or of the relation that the paths lead to, and its [members](#members-of-models), without groups 1–5; after `for NAME in ROW.` its paths alone. Nothing after a name that is neither, after a column and after a number. In a `shape`, after an enum its members; after a connector such as `postgres.` its functions. After `scalar`, and in the `anchor` and `step` lines of a recursive `let`, a dot leads to the columns of the relation before it |
| after `from "module" import` | what the module exports, `query orders`; after the kind, `import query`, the names alone. Nothing else, without groups 1–5 |
| in a `shape` | its fields |
| in a `model` | the columns and members of its relation, the relation as a row, and the names of the module; after the `on` of a path the columns of the relation and of the path's target alone |
| at the top level | the names of the module |
| in a comment or a string | nothing, without groups 1–5 |

Kinds are `5` for a column, `6` (Variable) for a row, `let` or parameter, `22`
(Struct) for a relation, `7` for a type or shape, `13` (Enum) and `20`
(EnumMember), `21` (Constant), and `3` for a function or relationship. The
`sortText` is the label after a `0`, which puts these names before the others
in a client that sorts. `completionProvider` names one trigger character, the
dot. Labels are the names alone: the client inserts the label.

### Members of models

The members of the model that the module declares or imports for a relation are offered with the relation's columns:
a path with kind `6` and `detail` `path to source customer`, a dimension and a measure with kind `5` and `dimension Date`
or `measure Decimal(34, 2)`. Over a path or an outer join a dimension has ` \| None`, and a measure keeps its type. A
measure is offered in `select`, in `having` and in a model, for no other clause reads one, and not in the argument of an
aggregate. No member is offered in the `on` of a JOIN or for the rows of an `any(...)`, which have fields alone; a row of
`group` has the paths and dimensions. `max(a, b)` and `min(a, b)` of two values are no aggregates. Behind a path to many
rows the fields and dimensions are offered in the argument of an aggregate of a query, and outside `where` in a query with
`group by`, whose keys they can be; elsewhere, and in a model, its measures and paths alone. A bare member whose name is that of
an input, of a `let`, of a parameter, of the row of a generator, of a column or of a member of another input is offered as
`ROW.NAME`. A path leads to the relation, and to the members, that the module of its model sees.

### Vocabulary and words of the buffer

Groups 1–4 are the same for every URI for the whole session. Each group is in
code-point order. The keywords are the words of the
generated lexer's literal names, with `True` and `False`, whose lexer rules
each have two spellings and so no literal name, and `model`, which the parser alone reads as a keyword. Left out are the words that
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
already a label of groups 0–4, such as `Int` or `count`, is not repeated.
Group 5 also leaves out the spelling of the identifier that contains the
request's position or ends at it: the word being typed, which VS Code's
word-based suggestions leave out too. The position counts UTF-16 units on the
buffer's lines, which `\r\n`, `\r` and `\n` end; a character past the end of
its line is the line's end, and a line past the last one leaves nothing out.
A URI that is not open, or whose text the server refused after an incremental
change ([LSP diagnostics v1](lsp-diagnostics-v1.md)), gets groups 1–4 only.

Groups 1–4 offer no window function, no function of the PostgreSQL extension
catalogs, which are not callable (D76.11; a call is PIE-S2103), and no
connector such as `postgres.table` but after its dot. There is no
`completionItem/resolve`, no use of the request's `context`, and no
`textEdit`, `insertText`, snippet, `documentation` or
`filterText`: the client inserts the label and filters by it. A request whose `textDocument.uri`
is not a string, or whose `position` is not two non-negative integers, returns
JSON-RPC `-32602`. Any other request gets the list, also on a URI that maps to
no path, and at a position past the end of its document.

Groups 1–4 change only with the grammar's keywords and the core catalog,
which ED.03 does not change; group 5 changes with the buffer, and group 0 with
the buffer and the last facts.

## Optional editor features

Each provider uses [LSP 3.17](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/)
with UTF-16 positions and the current document owner. The server advertises
each independently. A method outside the negotiated set receives `-32601`.
These features do not change diagnostic publication or the accepted source
language. No request here applies edits, emits SQL or opens a database.

| Client capability under `textDocument` | Provider and requests | Result |
| --- | --- | --- |
| `signatureHelp` | `signatureHelpProvider`, `textDocument/signatureHelp` | Triggers `(` and `,`, retrigger `)`. Signatures and the active argument of a recognized call, or `null`. |
| `inlayHint` | `inlayHintProvider`, `textDocument/inlayHint` | Labels in the requested range from current checked facts. No edits or resolve request. |
| `semanticTokens` with full requests and relative format | `semanticTokensProvider`, `textDocument/semanticTokens/full` | A legend limited to supported token types and a full stream of non-overlapping, single-line tokens. No modifiers, range requests or deltas. |
| `rename.prepareSupport` and `workspace.workspaceEdit.documentChanges` | `renameProvider` with `prepareProvider`, `textDocument/prepareRename` and `textDocument/rename` | The exact word range and placeholder, then a checked `WorkspaceEdit`. Either step can return `null`. |

Signature help scans the current buffer up to the cursor, including
incomplete calls. It distinguishes nested argument lists, strings and
comments. The catalog supplies built-in signatures. In a form that ends in
`...`, that parameter stays active for each further argument. A local declaration
or a resolved module supplies a `def` or `relationship` header. The header of a
module comes from the project's last finished analysis, also while the document
has an error. An edit of the open text of the module that the document imports from
takes all its headers away until an analysis has read that text. Where that module only
exports a `def` or `relationship` again, an edit of the module that declares it leaves
the old header until then. Ambiguous names and unknown qualifications give no
signature. A signature is a candidate for the call at that position, not a type-check
result.

Hints and tokens use current information only. A type label follows a
resolved name and carries the available digits and nullability. A measure
read with overlap keys carries `non-additive` for that read. A different
grouping or a total of the same measure can lack the label. Conflicting
hints at a position are omitted. The preferred token types are
`piettoMeasure`, `piettoDimension`, `piettoPath` and `piettoConstant`.
Clients may instead offer `function`, `property`, `namespace` and `variable`
respectively. Only clients offering `piettoUnresolved` receive that token,
and only for a name located by a current diagnostic.

### Rename checks

The server requires a complete, successful single-file or project analysis
without package dependencies and an unambiguous document and binding.
It follows exact occurrences of `let`, field, output and table declarations
and the names that implicit projections carry forward. An explicit alias
with its own spelling keeps that spelling. Column lineage alone does not
establish a shared name. The server rejects an unchanged name, a lexer word,
an invalid identifier or an edit that exceeds the source byte limit.

For a project, rename reopens the selected modules through the project
reader with the current editor overlays. It compares the text and uses
with the snapshot, then checks the proposed overlays together. The module
set, target identities, occurrence roles and rebased locations must still
agree, including for words the edit leaves alone. A collision or a changed
reader makes the whole request fail. So does a table that a `model` names,
whose header no edit reaches, and a field that a query reads from the rows of a
list, by `unnest` or by a generator over the list, or that a data rule reads in an
`any(... for o in group)`. A relationship over the rows of a table or query needs
their outputs under the names of its shape's fields, so a rename of one side fails
too. These additional checks run on rename.
They are outside the snapshot lookup costs of hover and definition.

Open documents have their LSP version in `documentChanges`. An unopened
module can receive edits only with both `rename.honorsChangeAnnotations`
and `workspace.workspaceEdit.changeAnnotationSupport`. Such a client gets
a confirmation annotation (`needsConfirmation`) on every edit. Closed
files use `version: null`. The client must review the current contents
before applying a proposal, since a file can change after the server reads
it. No contract, request, dependency, physical relation or external caller
is renamed by the server.

## Digits of `Decimal` results

In the body of a table or query, two hovers end with how the checker holds a
`Decimal` result: that of a built-in function's call that gives a `Decimal`, after
the function's sentence, and that of a `+`, `-`, `*`, `/` or `%` with a `Decimal`
result, which is a hover of its own and has no definition:

```text
avg(x: Int | Float) -> Float | None
avg(x: Decimal) -> Decimal | None
The mean of the values of x that are not None.
here: Decimal(22, 12) | None
rounded here, half away from zero
```

| Line | Where |
| --- | --- |
| `here: TYPE`, `operator /: TYPE` | the type of [Decimal results](../language.md#decimal-results), followed by what the check knows of None, as in every hover |
| `checked: a value that needs more than 38 digits is an error` | the exact digits can pass the type's, so the statement tests the value |
| `rounded here, MODE` | a quotient, an average and a `round` that can drop a decimal place, with the [mode](../language.md#rounding-modes) in words, such as `half away from zero` |
| ``here: the exact value, which the `round` around it rounds once`` | a quotient or an average, and each step on it, that [one `round`](../language.md#one-rounding) takes; in place of the lines above |
| ``rounded by each target in its own way; declare `Decimal(p, s)` to get one answer`` | a quotient or an average of a [bare `Decimal`](../language.md#bare-decimal-division) in a single file (PIE-S2114) |

They are what the check that made the snapshot found. A field of a project that is only
`Decimal` takes its digits from the contract, with the SQL, so there the type of an
operation on it is `Decimal`, without digits and without the `checked` line, and one
that rounds nothing has none of these lines. A `def` body has none of them either, since
its parameters take the digits of each call's arguments. An answer from the [last
facts](#last-facts-of-an-open-document) of a document has none of these lines, since the
values that a call is given can have changed, and an operator has no such answer.

## Number fixes

`textDocument/codeAction` answers first with the repairs of the diagnostics that
the range touches: one `CodeAction` of kind `quickfix` for each, whose title
starts with `Write` or `Declare`, whose `diagnostics` holds the diagnostic as it was published
and whose edit, a `WorkspaceEdit` with `changes`, replaces one text of the same
document. The [editor page](../editor-lsp.md#quick-fixes) lists them. The repair of an
aggregate that reads a row more than once has a title that starts with `To read` or `To count`,
and its edit can hold several texts of the document that do not overlap. Where exactly one measure of a model has
the refused aggregate, the repair `Read orders.order_total` writes it in the aggregate's place, but not in the
`ensure` of a data rule, which reads a measure only as an output. The
repair comes from the check with its diagnostic, so it is there for a document
with errors, which has no facts, and the edit is for the version that the
diagnostic was published for. A repair of a text of several lines is not offered, nor
one at a place whose text, but for spaces and parentheses, is not what the title names.
A division of a chain, such as `qty / id / 2`, is one diagnostic with the repairs of each
of its divisions.
A client without `codeActionLiteralSupport`, or whose `context.only` leaves out
`quickfix`, gets none, as for contract help.

## Contract help

A project that names an [emission
contract](../project-package.md#emission-contract-values) and a [catalog
snapshot](contract-snapshot-v1.md#the-snapshot) for a database family, in the
[`[contract.FAMILY]` table](pietto-config-v1.md#contract-table) of its
`pietto.toml`, gets help with the contract at each `source` whose connector
belongs to that family. Only documents of a schema 2 project or a schema 4
package root have it, a dependency's module included. The server connects to
no database and writes no file. It reads `pietto.toml`, the snapshot and, for
a code action, the contract and the project when the request is answered.
Each file is opened through the pinned project root, never through a symbolic
link, and an unsaved buffer stands in for a module's file as it does in the
analysis, and for the contract's file. A file that `[contract.FAMILY]` names is
no Pietto source: an open document of it is not checked and gets no
diagnostics, unless its name ends with `.pietto`. The same holds for a file of
another directory whose events the client sends because it matches a pattern
that the server registered, as below.

**Hover.** A hover of a source's name, in its declaration or where a relation
reads it, such as `from orders`, adds to the source's columns what the
snapshot holds for the relation that the connector names: a line with the
relation's kind and name and the snapshot's file, a line for each column with
its database type and `not null` or `nullable`, and a line for each key. A key
that proves nothing, such as a unique index with a `WHERE` clause, says why:

```text
source users
  id: Int
  name: Text | None
table public.users in snapshots/postgres.json
  id: bigint, not null
  name: text, nullable
  primary key (id)
```

A source that has no relation in the snapshot, or whose name two relations
have, keeps the hover it has without the snapshot, as it does when the snapshot
does not read.

**Code action.** `textDocument/codeAction` on a range that touches exactly one
`source` declaration answers, after any [number fix](#number-fixes), with at most
one `CodeAction` of kind `quickfix`:

| Title | Offered when |
| --- | --- |
| `Draft the contract entry from FILE` | the contract has no entry for the source, its open document is empty, or the contract file does not exist yet |
| `Update the contract entry` | the entry exists and drafting it again changes what `pietto contract check` finds for the source, or the entry does not read, as after a change of the shape |

The entry is the one that [`pietto contract
draft`](contract-snapshot-v1.md#draft) writes for this source, with
`--replace` for an update, and every other entry stays as it is. The server
reads the drafted contract and runs [`pietto contract
check`](contract-snapshot-v1.md#check) on it before it offers the edit. An
entry that does not read is never offered. When the check still has
findings for the source, the title names them, as in `Draft the contract entry
from snapshots/postgres.json; contract check then finds
source_null_unproven`: the shape and the database disagree, which no draft can
settle. An entry changed by hand settles one of them, `contract_field_missing`
of a field that no column of the table is named after, when it gives the field
another column.

The contract as a whole can still not read, because of the entries of other
sources that do not read: a changed shape that several sources have, or a
source that was removed or renamed. The title then names at most ten of them,
as in `Update the contract entry; the contract does not read until these
entries are repaired too: orders_archive`. An update at each such source
repairs its entry, unless it would undo a choice made by hand, as below: there
is no action then, and `pietto contract draft` drafts the entries again, with a
`--replace NAME` for each source whose entry does not read. The entry of a
source that is gone has no update and must be deleted by hand.

An update writes the whole entry again. The
[column of each field](contract-snapshot-v1.md#the-column-of-a-field) stays, but
for one that the table of a changed connector does not have. A
narrower range or an extra premise that someone put in the old entry is not
kept, so read the edit before you accept it. The draft command lists each promise it makes, such as a text
column's longest value, in the `review` list of its
[document](contract-snapshot-v1.md#draft); the action does not show that list.

The action's `edit` replaces the whole contract, as `changes`: the open
document's text where the client sent it, else the file's. A contract
file that does not exist yet is created by `documentChanges`, a `create`
operation and then the text.

Editors apply the edit to an open document and leave it unsaved, and a client
of this server sends the events of `*.pietto` documents alone. If the client
declares `textDocument.synchronization.dynamicRegistration`, the server
therefore sends one `client/registerCapability` request before it answers the
first `textDocument/codeAction` that asks for quick fixes, with
`textDocument/didOpen`, `textDocument/didChange` (`syncKind` 1 by default, 2 with [incremental sync](lsp-diagnostics-v1.md#documents-paths-and-freshness)) and
`textDocument/didClose` for the contract files that the `[contract.FAMILY]`
tables of the roots name. The pattern of each is `**/` and the file's path in
its project root, with a glob character in brackets. It names no root, because
a client that maps paths between its own system and the server's, as the VS Code
extension does for `wsl.exe`, maps the URIs that it sends and no pattern. Of
the documents that match, only the contract itself is ever edited.

A client can send `didOpen` of a document that is open already after its
response. So the server then sends a second `client/registerCapability` request,
whose `registrations` is empty, and code actions wait for the response to that
one. A file that `pietto.toml` names later is registered in the same way at the
next request, and a project without such a file causes no registration. With a
client that declares no dynamic registration, answers the first request with an
error, or does not send the contract by itself, the server sees only the saved
file: save the contract before the next quick fix.

There is no action:

- when the snapshot does not read, which `pietto contract check` explains, does
  not name exactly one readable relation for the source, or belongs to another
  family;
- when a PostgreSQL or MySQL connector still names the old entry's table
  and the snapshot has only [other matches](contract-snapshot-v1.md#draft)
  for that connector;
- when the contract does not read for another reason than its entries: it is no
  JSON, its `format`, `target` or `environment` is not valid, or it is above
  the 1 MiB limit, which the drafted contract must keep too;
- when the contract is open under two URIs, or had a change refused or
  unpaired UTF-16 surrogates in its text;
- when the contract file is empty and the client did not send an open document
  of it: the first quick fix creates an empty file and leaves its text unsaved;
- when the update would drop a field that the entry describes and the shape
  still has, as one whose column the relation no longer has or for which the
  contract names two columns, would give it another column of the same relation,
  as where the entry gives one column to two fields, or, on PostgreSQL
  and MySQL, would change a relation that the entry names and the snapshot still
  has. The editor also protects a field's column when the entry lacks
  the relation, its name or its namespace, or the target cannot use the
  name or namespace. Such a choice was made by hand,
  and an entry whose connector changed later looks the same. On DuckDB and SQLite
  the connector's string is the relation, so an entry of another one is
  updated. An entry that does not read is also updated when that drops a field
  whose column has the field's name, since it blocks the whole contract; the
  title then names `contract_field_missing`;
- when the project has an error, so that `pietto check --project` fails;
- for a range that touches no `source`, or two of them.

A client gets actions only if it declares
`textDocument.codeAction.codeActionLiteralSupport`, and the creating edit only
if its `workspace.workspaceEdit` declares `documentChanges` and the `create`
resource operation. A `context.only` that does not include `quickfix` gets
`[]`; the rest of `context`, `diagnostics` included, is ignored. There is no
`codeAction/resolve`, no command and no `workspace/applyEdit` request: the
client applies the edit. A `textDocument.uri` that is not a string, or a
`range` that is not two positions, returns JSON-RPC `-32602`.

## Capability and client boundary

`initialize` advertises
`hoverProvider`, `definitionProvider`, `referencesProvider`,
`documentSymbolProvider`, `documentFormattingProvider`, `workspaceSymbolProvider` and
`codeActionProvider` (`true`),
`documentLinkProvider` (`{"resolveProvider": false}`) and
`completionProvider` (`{"triggerCharacters": ["."]}`) alongside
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

No completion resolve,
range or on-type formatting, symbol, link or code action resolve, model view,
capability matrix, SQL preview change, execution, or workspace mutation by the
server is included.

## Performance and verification

Each successful single-file check or retained project module contributes
one set of facts. Change declarations and shape references are detached
during the existing parse of the selected text, including any valid overlay.
Only the final pass can retain them. A retry discards the preceding pass's
facts and no additional parse or file read is needed. The projection is
bounded by the checked modules' declaration, exact-resolution
and import statement occurrences and by the size of their column lineage,
which is built once per analysis from the scripts that the analysis parsed. A
references request passes once over the snapshot's modules. Each fact request performs only current-epoch
lookups, and a workspace symbol request one pass over the current snapshots:
zero parse, semantic-analysis, project-check, or IR calls. That pass looks up
each module's URI and owner among the open documents and the roots and matches
each declaration's name once, so it costs
O(modules × (open documents + roots) + declarations); a document link request
makes the same lookup for each of its links. Formatting makes one
`format_source` call on its buffer and no other. Completion builds groups
1–4 once per process, from the lexer's literal names and the core catalog. A
request copies them, scans the request's open buffer for its words and lines
and for the position, then sorts the buffer's
distinct identifiers and adds the names that the last facts hold for the place:
zero generated-lexer, parse, semantic-analysis,
project-check, or IR calls, in time linear in the vocabulary, the buffer's
length and those names plus that sort. The last facts of an open document
share their values with the snapshot that made them, and each edit compares the
document's old and new text once to know which words it kept. [Contract help](#contract-help) keeps nothing between
requests: a hover of a source reads `pietto.toml` and the snapshot, which has
at most 16 MiB, and a code action also reads the contract and checks the
project once. There is no persistent cache.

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
