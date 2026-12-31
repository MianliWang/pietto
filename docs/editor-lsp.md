# Editor support: `pietto lsp` (frozen protocol, alpha editor features)

`pietto lsp` checks files and configured projects for diagnostics, supplies
hover, go-to-definition, the references of a source field, document and
workspace symbols, and links on import paths from the same analysis, formats
the open buffer as `pietto fmt` formats a file, completes the names that a
place can read, Pietto keywords and builtin names, repairs a refused number with
a [quick fix](#quick-fixes), and drafts a source's
[emission contract entry](#contract-entries-for-a-source) from a catalog
snapshot. A client can also request [signature help, inlay hints, semantic
highlighting and rename](#optional-editor-features). Backend refusals (`PIE-B...`) still appear only in
`pietto emit-sql`.

The protocol, lifecycle, full-document synchronization, UTF-16 position,
project-overlay, conflict, diagnostic, resource, and trust rules are the
[LSP diagnostics v1](spec/lsp-diagnostics-v1.md) contract. SQL preview uses
the CLI separately. The server never runs SQL.
From the freeze release `0.2.3` that protocol is frozen, while the
editor features below, partial project analysis and the editor-only messages
stay alpha, as its [stability section](spec/lsp-diagnostics-v1.md#stability)
states.

Hover and go-to-definition answer for every name that the analysis resolves, in
every clause of every table and query, in a single file and across the modules
of a project: columns, outputs, `let` names, parameters, constants, sources,
tables, queries, the row names of JOINs, relationships, `def` functions,
shapes, types, enums, imports, the paths, dimensions and measures of a
[model](language.md#models-paths-and-measures), and the tables and columns of a
`change` block.

- A column, an output, a `let` and a parameter show their type, with `| None`
  when the value can be missing at that place, as after a `left join`, and with
  `(nullability unknown)` when the check does not tell, as for `matches(name, "a")`:

  ```text
  field name: Text | None
  ```

- A source, table, query, shape or row name shows its columns:

  ```text
  row c of source customers
    id: Int
    name: Text
  ```

- A model shows its relation with the keys and each member with its type, a path
  how many rows it reaches and the key that says so, and a dimension or a measure
  its type and its definition:

  ```text
  path customer: source customer, at most one per orders row (customer_key(c_custkey)); optional, its fields may be None
  path lines: source lineitem, many per orders row (no key of lineitem matched); each lineitem row has at most one orders row (order_key(o_orderkey))
  ```

  Where a query reads a measure, the hover also says
  [how the query computes it](spec/lsp-editor-facts-v1.md#models):

  ```text
  measure line_quantity: Decimal(34, 2) = sum(l_quantity)
  counted once per lineitem row reached from orders through lines
  computed from the rows of the query that reach lineitem, grouped by n_name (grain, branch 1)
  additive
  ```

- A `def` shows its signature. A built-in function shows its signatures and one
  sentence, the ones of the [function table](language.md#function-table):

  ```text
  round(x: Float) -> Float
  round(x: Decimal, digits: Int = 0, mode: Text = "half_away_from_zero") -> Decimal
  The nearest value with digits decimal places; a tie rounds away from zero.
  ```

- A built-in call that gives a `Decimal`, and a `+`, `-`, `*`, `/` or `%` with a
  `Decimal` result, show [its digits](spec/lsp-editor-facts-v1.md#digits-of-decimal-results),
  whether a value can need more of them, and where and how a quotient is rounded.
  A field of a project that is only `Decimal` takes its digits from the contract, so an
  operation on it shows the rounding alone:

  ```text
  operator /: Decimal(22, 12) | None
  rounded here, half away from zero
  ```

Go-to-definition leads to the place that introduced the name: the shape field
of a source's column, the output of the table or query that is read, the `let`,
the parameter, the item of a model for each step of `customer.nation.n_name`, or
the declaration in another module, through imports and re-exports. In a schema-v4 package root a `package:` import leads to the
dependency's module. Built-in types and functions have a hover and no
definition. Keywords, literals and the options of a type have neither. The
outline lists named top-level declarations in source order, including `def`
functions, relationship templates, constants and models.

A file that does not check, such as one that you are typing in, keeps the
answers of its last good analysis: hover and go-to-definition still work at
each word that you did not change, and lead to where the declaration stands
now. A changed word has no answer until the file checks again, and neither has
a word that is read through something you changed: after an edit of `from orders`,
the columns of that query wait for the next good analysis, as those of a
source do after an edit of its shape's field.

Hover on the name of an output column of a table or query, its alias or, without
one, the field it selects, also shows the source fields that its value reads,
through lets, upstream tables and queries, imports and packages:

```text
output spent: Decimal
reads: orders.amount, models/rates.pietto/rates.factor
```

A field of another module is written with that module's path, each field
appears once, in read order, and an output that reads no source field has no
such line. Hover on the name of a table or query in its declaration also shows
the declared rules of the data that it relies on and
[what for](spec/lineage-v1.md#premises):

```text
query first_amount
  customer_id: Int
  amount: Decimal | None
premises: orders.customer_id.not_null (read); orders.placed.not_null (read); orders.placed_key (ordered_value)
```

"Find all references" on a source field, at its shape field or at
any read of it, lists every place where the value or a row role (a JOIN, WHERE,
GROUP BY, ORDER BY and the others) of a table or query reaches that field, in
every module of the project: the locations that
[`pietto explain --lineage --uses`](spec/lineage-v1.md#readers---uses) reports.
A shape field stands for that field of every source of the shape; the editor
decides whether the shape field itself is in the list. So a place that reads
the field only through an upstream column is a reader too, while the read
inside a `let` is listed as the place that reads the `let`.

Workspace symbols list the outline's declarations of every module of the
configured roots and of every other open document: the roots in `projectRoots` order, each
root's modules in the order `pietto check --project` selects them, then the
other open documents in URI order, each in source order. A declaration is
listed when the characters of the query appear in its name in order, ignoring
the case of ASCII letters, and every declaration is listed for an empty query;
a name declared twice is listed twice. The path of each import in a schema-v2
project module, or in a module of a schema-v4 package root, is a link to the
module that `pietto check --project` resolves it to (in a package root, a
`package:` target links to the dependency's module), even when that module has
errors of its own. There is no link in a single file, and none to a module
that the check left out, whose file shows a root, URI or file-name conflict
diagnostic, or whose open document had a change refused, until that document
is reopened.

Apart from the hover and go-to-definition of a file that you are editing,
these requests return no facts for stale or failed analyses, omitted modules,
modules with errors of their own, modules of a legacy-flat
(`schema_version = 1`) root, unknown types, ambiguous ranges, or a file that
shows a root, URI or file-name conflict diagnostic. A file that no root selects
is checked alone under each URI it is open under, so each such buffer keeps
its own facts. Beside a project module with an error, the other modules keep their
facts, but no use navigates into that module; only an import path links to it.
A request waits while an analysis
of its document, or of a project root that contains it, is pending, and has no
result if the document changes first or the server shuts down. A workspace
symbol request waits while any analysis is pending. Requests query
the current snapshot without rechecking or reading files, except for the
[contract entries](#contract-entries-for-a-source) below. The server does not
watch external disk changes; project facts refresh when its existing document
notifications cause a new analysis. The
[editor facts contract](spec/lsp-editor-facts-v1.md) defines the exact
availability and client-capability rules.

Clients can set `initializationOptions.incrementalSync` to `true` and
send [UTF-16 range edits](spec/lsp-diagnostics-v1.md#documents-paths-and-freshness)
after the server replies with `textDocumentSync.change` 2. Each edit in a
notification applies to the result of the one before it. Diagnostics use
the final buffer and version. Reopen the file if an edit is refused.
Full-document synchronization remains the default.

For schema-2 projects the server can reuse a module's parsed syntax
while you edit another file. Each root has its own in-memory cache.
The server chooses the current open buffer or disk text for each path
before checking for a match. Closing a buffer restores the disk version.
Each pass still checks the project together and computes fresh diagnostics
and editor facts, including for unchanged files that import an edited one.
Each edit also lists the directories that the `include` patterns of its root
reach. To keep edits fast, name in [`exclude`](spec/pietto-config-v1.md) each
directory without sources that is large, such as `node_modules/**`, or that a
build writes.

Formatting a document formats the text in the editor, not the file on disk:
the server answers with one edit of the whole buffer that gives what
`pietto fmt` prints for that text, with no edit when the buffer is already
formatted, and with nothing when `pietto fmt` would refuse it (a parser error,
a header line, the size limit, or output that formatting would not keep), when
the document is not open, when its last change was refused, or when the editor
sent unpaired UTF-16 surrogates. It does not wait for the analyses that edits
schedule, although one that is already running ends first. It writes no file
and ignores the editor's tab and whitespace options, because `fmt` has one
layout.

Completion offers first the names that the place can read, each with its type or
what it is:

- in a table or query, the columns of the relations that it reads, written
  `row.name` where two of them have the name or `capture` brings the row, then its row names, `let` names
  and parameters, and the functions, relationships and constants in
  scope; in `having`, `qualify`, `order by` and `ensure` the outputs of its
  `select` too;
- with the columns of a relation that has a model, the paths and dimensions of the
  model, and in `select` and `having` its measures: `path to source customer`,
  `dimension Date`, `measure Decimal(34, 2)`. In a model, the columns and members
  of its relation;
- after `from`, `join`, `in` and the other words before a relation, the tables,
  queries, sources and relation `let`s in scope;
- after a dot, only the columns and members of the input or the path before it, as
  after `orders.` and `orders.customer.`, and nothing where neither stands before it; behind a
  path to many rows, as after `orders.lines.`, a column only where the query can read one.
  After `scalar`, and in the `anchor` and `step` lines of a recursive `let`, the columns of the
  relation before the dot;
- after `for l in`, the paths too, whose rows an `any(...)` tests;
- after `from "module" import`, what that module exports.

They come from the last good analysis of the file and from the text around the
cursor, so a half-typed line or a misspelled word does not hide them, nor does
a misspelled relation after `from` or `join` hide its columns. A file
that never checked since you opened it has none. A comment and a string are
offered nothing. In every other place than
after a dot or in an import, the keywords that current
Pietto source writes follow, `True`, `False` and `None` included, the builtin types,
the builtin scalar functions and aggregates, `total` among them, and then every other name that the
open file writes outside comments and strings, except the word you are typing. The editor
filters the list as you type. The words of the file are read without a check,
and one that is spelled like a keyword, such as a field named `order`, is
offered only as a name that the place can read.
The fixed part offers nothing that `pietto check` refuses, such as
`satisfying`, `semi join` or the PostgreSQL extension functions,
and no window function. Completion never waits for a pending analysis: the server
answers it as soon as it reads the request, which can be after an analysis
that is already running ends. The dot is its trigger character. A word that is
both a keyword and an aggregate, such as `first`, appears once as each.

On a development host of VS Code 1.145.2 with default settings and the Pietto
extension, the keywords and builtins alone replaced the editor's word-based
suggestions in a `.pietto` file: the start of a field, `let` or relation name
of the open file had "No suggestions.", while the extension's snippets stayed.
The names of the file are in the list so that they are still suggested. Words
of other open files, which VS Code's word-based suggestions can offer, are
not.

## Optional editor features

These alpha features need the Pietto `0.2.10` server and a client that
asks for them during initialization. Check the
advertised capabilities when two builds have the same version number.

- **Signature help.** Type `round(` or `quantile(` to see the parameter
  list. A comma advances the active parameter of that call, up to a last
  `...`, which stands for all further arguments. Commas inside
  nested calls and strings do not. The server can show a `def` or
  `relationship` signature from a local declaration or a resolved import
  while the call is incomplete. A signature does not prove that a call will
  type-check.
- **Inlay hints.** Turn on inlay hints in your editor to see types beside
  `let` names, selected outputs and model members. A type can include
  `Decimal` digits or `| None`. A `non-additive` label belongs to that
  measure read. For example, a single order can contribute to several
  shipping modes. Summing their subtotals can count the order twice.
  Check the overlap keys in the measure's hover before adding subtotals.
- **Semantic highlighting.** A theme can distinguish measures, dimensions,
  model paths, constants and unresolved names. Exact colors depend on the
  client and theme. Diagnostics still explain any error.
- **Rename.** Start on the name of a `let` that holds a value or a relation, a
  field, a named output or a table. The server does not rename a query, a source,
  an input row or a window. It also refuses a table that has a `model`, a field
  that a query reads from the rows of a list, by `unnest` or as in
  `sum(o.total for o in row.list)`, and one that a data rule reads in an
  `any(... for o in group)`. Where a relationship compares the rows of a table or
  query, their outputs and the fields of its shape need the same names, and the
  server refuses to rename one side alone. It follows the binding through imports
  and implicit output names.
  For example, changing a field in `select id` can also rename the result
  column. An explicit `select item = id` keeps `item`. The server checks
  the proposed buffers together and refuses a collision, changed binding,
  incomplete analysis or project with package dependencies. It cannot
  update callers outside the checked files, including JSON contracts,
  model requests, database objects and downstream code. Review affected
  names before applying the edits in your editor. When a client cannot
  request confirmation for unopened files, open all affected modules first.

The [protocol details](spec/lsp-editor-facts-v1.md#optional-editor-features)
describe the required client capabilities and when the server declines a request.

## Quick fixes

A diagnostic about a number, a time zone, a word of Python or a subtotal whose repair needs no
decision offers it as a quick fix, and PIE-S2106 one for each of its two ways:

| Diagnostic | Quick fix |
| --- | --- |
| PIE-S2105, a `Decimal` beside a `Float`, as in `qty * 0.5 + f` | `Write Float(qty) * 0.5 + f` |
| PIE-S2106, `qty / 2` of two `Int` values | `Write Float(qty) for qty`, or `Write Decimal(qty) for qty` |
| PIE-S2104, `Decimal(price, 12, 2)` of a value with more decimal places | `Write Decimal(round(price, 2), 12, 2)` |
| PIE-S2104, `Decimal("1e-4")` and the mode `"half_up"` | `Write Decimal("0.0001")`, `Write "half_away_from_zero"` |
| PIE-S2391, PIE-S2364 and PIE-S2395, a number that the `Decimal(p, s)` of a constant, a VALUES column or a `def` parameter does not hold | `Declare Decimal(5, 2)` |
| PIE-P1000, `1e-4`, `.5` and `5.` | `Write 0.0001`, `Write 0.5`, `Write 5.0` |
| PIE-S2103, a word of Python that has the same value in Pietto, as in `email.lower()`, `code.rjust(5, "0")` and `fee.fillna(0)` | `Write lower(email)`, `Write lpad(code, 5, "0")`, `Write coalesce(fee, 0)` |
| PIE-P1000 and PIE-P1005, `kind in ["a", "b"]`, `kind in {"a", "b"}`, `paid is True`, `n // 2`, `n ** 2`, `0x10` and `"a" "b"` | `Write ("a", "b")`, `Write coalesce(paid, False)`, `Write (n - (n % 2 + 2) % 2) / 2`, `Write n * n`, `Write 16`, `Write "ab"` |
| PIE-S2104, a time zone that is misspelled, as in `local(i, "america/new_york")` | `Write "America/New_York"` |
| PIE-S2393, a key of [subtotals](language.md#subtotals-and-totals) that is selected without its flag, as in `select nation, n = count()` | `Select all_nation`, which writes `, all_nation = grouping(nation)` after the key |

The edit replaces that text alone, in your editor; the server writes no file.
`pietto check` states the same repair in its message. `code.strip()` becomes `trim(code)`, which takes
spaces alone and keeps tabs and line ends.

A total that adds a row more than once (PIE-S2381, PIE-S2333) can mean two things, and has a
quick fix for each where the text of the query can be moved for both:
`To read each row of orders once` and `To read it once for each row of lines`. The fix puts
a table with the first query above yours and changes your query to read it, or writes another
aggregate, such as `count_distinct(order_id)`, in the place of yours. [Through a
table](language.md#through-a-table) says what each means. The editor offers both and picks
neither: where one of the two cannot be an edit, the message alone has the texts. That is so
for a query with `distinct`, `qualify`, a named window, a relation `let`, a parameter in its
`where`, more than 32 aggregates or one that has no part in the first query, for a window whose query shows a
field of the line, and where a table has to select a key first.

Where a [model](language.md#aggregates-beside-a-model) has a measure for the refused aggregate,
the fix `Read orders.order_total` writes that measure in its place. It is
there where exactly one measure has the same aggregate and argument, and for a `count()` beside
a path to many rows where the model has a measure `count()`. In the `ensure` of a data rule there is
no such fix: it reads a measure only as an output of the rule's `select`.

There is no quick fix:

- for `m.clip(None, cap)` when `cap` can be None. Pandas keeps `m` on that row, whereas
  `min(m, cap)` returns None. The same applies to a lower bound and `max`.

- for `code.zfill(5)` or `code.zfill(width)`. With a leading sign, `lpad` would give `00-12`
  where Python gives `-0012`. For `code.casefold()`, `lower` would keep a `ß` that Python
  turns into `ss`. For `code.expandtabs()`, `replace` writes the same number of spaces for each tab,
  while Python fills to the next multiple of 8 columns. A call whose message leaves out an argument also has no edit.

- for PIE-S2393, where the proposed name could clash with a binding, output or bare
  read in the file or project, including a reader's `let`, JOIN or `any(...)`. The name must
  fit in 63 bytes and stay distinct even on a target that ignores case. There is no edit
  for a query with `select distinct` (a flag can split rows that would count as one),
  with `limit` (its order may need the flag too), or read by a set operation (its columns
  would no longer pair). This includes every operand of `except` and `intersect`,
  even though only the first supplies the result values.
  In a project, `nation in places` and `nation not in places` require `places`
  to have exactly one column. The editor keeps the warning on `places` and
  offers no edit, even if the test imports it under another name.
  If you need the flag, have the test read a separate table that selects only
  `nation` from `places`. The quick fix can then add the flag to `places`.
- for a truth test of a value that is no `Bool`, such as `n is True` of a number: the message alone names
  `coalesce(n, 0) != 0`;
- where it would replace text of several lines;
- where the text at that place is not what the message names: a constant that Pietto
  computes, as the `60 * 60` of `60 * 60 / qty`, a name of a constant, a `let` name that
  stands for a text, a number written `1_000`, a conditional, and a window;
- with `Decimal(...)`, for PIE-S2106 where a source is a `sqlite.table`, since SQLite SQL
  divides no `Decimal`;
- with `Float(...)`, for `qty / id` in a project, which converts both values.

The fixes of PIE-S2106 give a fraction. Where an `Int` must stand, as in the body of a
`def` that returns `Int`, `check` then refuses the fraction: change that type too, or
keep the warning.

## Contract entries for a source

SQL for an existing database needs an [emission
contract](project-package.md#emission-contract-values), which says how each
source field is stored. Take a [catalog
snapshot](spec/contract-snapshot-v1.md#the-catalog-query) of the database
with your own client, and name both files in `pietto.toml`, in the table of
the database family:

```toml
[contract.postgres]
emission_contract = "contracts/postgres.json"
snapshot = "snapshots/postgres.json"
```

Then, on a `source` whose connector belongs to that family:

- hover on the source's name adds the columns of its database table with their
  types, whether each can hold NULL, and the keys;
- a quick fix `Draft the contract entry from snapshots/postgres.json` writes
  the entry that is missing. It creates the contract file when there is none;
- after the database or the shape changed, or on DuckDB and SQLite the
  connector, a quick fix `Update the contract entry` drafts the entry again. It
  replaces the whole entry, a narrower range that you wrote in it included, and
  keeps the [column of each field](spec/contract-snapshot-v1.md#the-column-of-a-field).

A quick fix writes the entry of its own source alone. If other entries do not
read either, as when two sources share the shape that changed, the title names
them: use the quick fix at each of those sources. No quick fix removes an
entry. When you remove or rename a source, delete its old entry from the
contract by hand, because the whole contract does not read while it is there.

A PostgreSQL or MySQL entry names the table that the SQL reads, and that can
be another one than the connector names. So after you change such a connector,
the SQL still reads the old table, and no quick fix changes that while the
snapshot still has the old table. `pietto contract draft --replace NAME` drafts
the entry of the source `NAME` again, from the table that the connector names.
If the connector still names the original table but the snapshot has only
a namesake, the editor offers no update and the command reports
[`draft_relation_conflict`](spec/contract-snapshot-v1.md#draft). On MySQL a
change in ASCII letter case alone in the schema or table name can still
name the old table on a server that ignores case. To switch tables,
qualify the connector with a different schema, edit the entry's
`relation` or remove the entry before drafting again.
If several entries do not read, add a `--replace NAME` for each of them, as one
that still does not read refuses the draft. If the table lost a field's column,
write the new column into the entry by hand or take the field out of the shape.

When two fields share a column, the editor offers no update that would move
either field to another column of the same table. This protection also holds
when the old entry lacks the table name or namespace, or either is invalid
for the target. For example, a MySQL table or database name ending in a tab
cannot establish that the connector changed tables. On DuckDB and SQLite,
changing the connector to a different table can give you an update that
maps each field to its own column there.
If the contract names two different columns for one field on the same table,
correct the entry by hand.

Most editors leave the contract unsaved after a quick fix. An editor that
accepts [new registrations](spec/lsp-editor-facts-v1.md#contract-help), as VS
Code does through its standard client, tells the server of that text, and you
can use the next quick fix at once, also where the editor runs on Windows and
the server through `wsl.exe`. With any other editor, save the contract before
the next quick fix: the server knows only the saved file, and an edit made for
it would damage the unsaved text.

The entry is the one that `pietto contract draft` writes, and the server
checks it as `pietto contract check` does. If the shape and the database still
disagree, for example on a column's type, the title says what the check finds.
Your editor applies the edit; the server writes no file and connects to no
database. Take a new snapshot after each change of the database: the server
sees only what the snapshot holds. [Contract
help](spec/lsp-editor-facts-v1.md#contract-help) has the exact rules and the
cases without a quick fix.

## The Pietto extension for VS Code

The [Pietto extension](https://marketplace.visualstudio.com/items?itemName=MianliWang.pietto-vscode-extension)
and the compiler have separate versions. In extension
[`0.5.0`](https://github.com/MianliWang/pietto-vscode-extension/blob/e8fc0b53edf386dffe37087a49ac68ebf96ababa/README.md),
use **Pietto: Select Python Interpreter** in a trusted workspace. Hover over
the Pietto status item to check which server features are available.

With the published Pietto `0.2.9` wheel, use **Pietto: Select Explicit
Project Root** to select the folder containing `pietto.toml`. Open
**Pietto Models** to browse the saved catalog. Save pending edits before
clicking a model or member to open its declaration. A refresh invalidates
the old entries. Open a saved request and run **Pietto: Preview Model
Request SQL** to review the SQL and measure metadata without executing it.

The `pietto.sqlDialect` setting covers PostgreSQL, MySQL, SQLite and, for
projects, DuckDB. Use the Pietto `0.2.10` CLI or Python API to compile
[warehouse SQL](spec/warehouse-sql-v1.md) for Snowflake, BigQuery, Trino
or Redshift. Pietto `0.2.10` also adds index advice and
[optional editor features](#optional-editor-features). The latter depend
on what the client and server negotiate.

The extension uses the [vocabulary file](#the-vocabulary-file-alpha) and
tests the grammar against compiler examples. Its `model` snippet needs
Pietto `0.2.9`. The `change` and `recursive` snippets need `0.2.7` or later.
[Extension CI](https://github.com/MianliWang/pietto-vscode-extension/actions/runs/52589708857)
exercised the Windows host with `0.2.9`.

### Earlier extension checks

The Phase75 acceptance used the Pietto extension for VS Code `0.2.0`, commit
`5484ebdb` of the repository `MianliWang/pietto-vscode-extension`. It starts
`pietto lsp` through `vscode-languageclient` 9.0.1 and sends its setting
`pietto.projectRoots` as the `projectRoots` initialization option. Its
acceptance, which the [Phase75 route](phases/phase-75/route.md) requires, ran
in VS Code 1.145.2 on the batch-1 head `ff1aa713`. The independent extension
has since published newer versions; [status](status.md) records its current
repository state separately from the owner's Marketplace upload. Follow
its repository's installation instructions. The extension `0.1.0` accepted
only Pietto `0.1.2`.

The extension starts the server by calling
`pietto.cli.main(argv: Sequence[str] | None = None) -> int`, the documented
entry point of the `pietto` command. It runs the command with `argv` as its
arguments, or with `sys.argv[1:]` when `argv` is `None`, and returns the exit
status that the command exits with, so `main(["lsp"])` runs `pietto lsp`. Its
name, signature and meaning hold from the freeze release `0.2.3`.

### The sync script's tool contract (`0.2.3` only)

This historical section is for maintainers reproducing the old Python
implementation. For the Rust compiler, skip to the
[packaged vocabulary](#the-vocabulary-file-alpha).

The extension's language sync script, `tests/sync_language.py` in the
extension repository, depends on the names and files below, and only on
these; beside them it reads every file of the Pietto tree it is given only to
hash them into a tree id. The contract is bound to the Python
implementation and holds only in the freeze release `0.2.3`: `0.2.4`
retired `pietto.generated`, `pietto.indentation` and the AST
objects of `pietto.parser_api` (see the
[roadmap](roadmap.md#phase90-scope)). For newer versions use the
[vocabulary file](#the-vocabulary-file-alpha). In `0.2.3` the module paths and names below hold;
what they return follows the installed
release's grammar and vocabulary, so tokens, keywords, rules and built-in
names may change in any release. Any other name of these modules is
internal.

- `pietto.generated.PiettoLexer.PiettoLexer`, with its `symbolicNames` and
  `literalNames`, the token type of each keyword rule, and the token types
  `NEWLINE`, `LPAREN`, `RPAREN`, `WINDOW`, `COLON`, `IDENTIFIER`, `ASSIGN`,
  `STRING`, `UNTERMINATED_STRING` and `NUMBER`;
  `pietto.generated.PiettoParser.PiettoParser`, with its token types `INDENT`,
  `DEDENT` and `CONSTANT_NAME`, its `script()` rule and its rule contexts
  `IdentifierContext`, `SoftKeywordContext` and `TypeArgumentNameContext`.
- From the ANTLR runtime that Pietto depends on: `CommonTokenStream`,
  `InputStream`, `ListTokenSource`, `PredictionContextCache`, `Token` with
  `Token.EOF`, `TerminalNode`, and `LexerATNSimulator`, which the script
  subclasses (its constructor, `consume`, `line` and `column`, and its
  input's `LA` and `consume`) and sets as a `PiettoLexer`'s `_interp`; a
  lexer's `atn`, `decisionsToDFA`, `removeErrorListeners()` and
  `nextToken()`; a token's `type`, `line`, `column`, `text` and
  `tokenIndex`; a parser's `removeErrorListeners()` and
  `getNumberOfSyntaxErrors()`; and a tree node's `symbol`, `parentCtx` and
  `getChildren()`.
- `pietto.indentation.join_parenthesized_lines(tokens, *, newline_type,
  open_type, close_type, window_type, colon_type, path)` and
  `pietto.indentation.inject_indentation(tokens, *, newline_type, indent_type,
  dedent_type, path)`, with the `tokens` and `diagnostics` of their results.
- `pietto.parser_api.parse_source(source)`, with the `ast` and `diagnostics`
  of its result and each diagnostic's `code` and `message`.
- Read as text: in `grammar/Pietto.g4`, the lexer rules whose spellings are
  all words of letters and the parser rules `identifier`, `softKeyword` and
  `typeArgumentName`; the built-in names that `src/pietto/semantic/catalog.py`
  (its `BuiltinFunction(...)` calls, `SPECIAL_BUILTIN_FUNCTION_NAMES` and
  `BUILTIN_TYPE_NAMES`), `src/pietto/semantic/aggregates.py` (the sets that
  `semantic_aggregate_call_name` tests) and
  `src/pietto/semantic/window_semantics.py` (`WINDOW_FUNCTION_NAMES`) define;
  and the `pietto` blocks of `README.md`, `docs/language.md`, `docs/style.md`
  and `docs/worked-example.md` and the files `examples/**/*.pietto`.

A diagnostic's `message` is in the contract as a field, not as a text: the
script's test of the prefix `This spelling is not accepted by the modern
syntax.` reads a text that may change as every diagnostic text may.

### The vocabulary file (alpha)

The installed package carries `pietto/vocabulary.json`, which
`importlib.resources.files("pietto").joinpath("vocabulary.json")` reads, and
a Pietto tree carries the same bytes as `grammar/vocabulary.json`.
`scripts/gen_vocabulary.py` writes both from the generated parser and the
semantic catalogs. The file is a JSON object:

- `lexer` and `parser` hold the generated lexer's and parser's
  `symbolicNames` and `literalNames`, and `parser` its `ruleNames`, as the
  generated classes list them. A token's type is the index of its name in
  `symbolicNames`. The parser's list extends the lexer's with the names in
  the `tokens` block of `grammar/Pietto.g4`, including `INDENT`, `DEDENT`,
  `CONSTANT_NAME` and contextual tokens such as `MODEL` and `ROLLUP`.
  The lexer's `literalNames` lists only the tokens of one literal, so from
  `TRUE` on its index is not a token type.
- `builtins` holds, each sorted, the built-in `functions`, the
  `specialFunctions`, the built-in `types`, the `aggregates`, the
  `groupTestAggregates`, the `windowFunctions` and the `measureFunctions`, which take a
  measure of a model.
- `schema` is `pietto.vocabulary.v1`.

From `0.2.4` read names from the vocabulary. It carries no lexer or
parse tree. When regenerating fixtures from trusted sources, use the
matching native parser and the development oracle in `tools/parser_oracle`.
For syntax checks use `pietto.parser_api.parse_source(text).diagnostics` or
`pietto check FILE --format json` ([CLI JSON v1](spec/cli-json-v1.md)).

The file is alpha and for the editor extension only: its name, location and
format may change in any release, and its content follows the release's
grammar and catalogs.

## Another editor

Any client that can start a command over stdio can run the server. In VS Code
use the [Pietto extension](#the-pietto-extension-for-vs-code), which registers
the language `pietto`. Where no extension does, VS Code opens a `.pietto` file
as `plaintext`, also when `files.associations` names `pietto`.

These settings use a fictional project at `/srv/harbor-sales` with
its `pietto.toml` at that root:

- **Command:** `/opt/venvs/pietto/bin/pietto` with the argument `lsp`, the
  `pietto` of your Python environment. On Windows it is a path such as
  `C:\venvs\pietto\Scripts\pietto.exe`.
- **Documents:** the `*.pietto` files. The server takes any language id.
- **Initialization options:**
  `{"projectRoots": ["/srv/harbor-sales"]}`. JSON writes a Windows
  path as `"C:\\work\\harbor-sales"`. The server takes no root
  from the folder that is open in the editor.

Open `harbor-sales/models.pietto`. The server reports its errors and those of
the project's other modules. Run only one Pietto diagnostics source for a file:
if another tool of the editor runs `pietto check` on save, turn that off, or the
two sets of diagnostics mix.
