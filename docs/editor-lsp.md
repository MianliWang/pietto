# Editor support: `pietto lsp` (frozen protocol, alpha editor features)

`pietto lsp` checks files and configured projects for diagnostics, supplies
hover, go-to-definition, document and workspace symbols, and links on import
paths from the same analysis, formats the open buffer as `pietto fmt`
formats a file, and completes Pietto keywords, builtin names and the names
the file writes. Backend
refusals (`PIE-B...`) still appear only in
`pietto emit-sql`.

The protocol, lifecycle, full-document synchronization, UTF-16 position,
project-overlay, conflict, diagnostic, resource, and trust rules are the
[LSP diagnostics v1](spec/lsp-diagnostics-v1.md) contract. In
particular, it has no context-aware completion, SQL preview or execution
feature. From the freeze release `0.2.3` that protocol is frozen, while the
editor features below, partial project analysis and the editor-only messages
stay alpha, as its [stability section](spec/lsp-diagnostics-v1.md#stability)
states.

Hover describes resolved type and `from` references, field and `let` reads
and relationship calls. Go-to-definition follows their exact declaration,
including supported imports and re-exports inside a configured schema-v2
project or schema-v4 package root, where a `package:` import leads to the
dependency's module. Builtin types have a hover description but no authored definition.
The type references with these facts are the base of a type alias and the type
of a shape field and, in a single file, also the parameter and return types of
a `constraint` or `derive` and the type that a conversion such as `Text(n)`
names outside a `def` body. A field read defines the shape field when its
relation reads a source; a field of another relation, such as a relation let,
has a hover but no definition. In a single file these are the field reads of a
JOIN relation and relationship calls; in a project, the field and `let` reads
of `let` values, `select` items and `where` of a relation without JOIN, and a
`from` that reads a relation let. The outline lists named top-level
declarations in source order, including `def` functions, relationship templates
and constants. A read of a constant has no hover or definition, as a `def` call
has none. Other reads, `def` calls and parameters,
relationship parameters, and a `from` that reads a table-function input have no
hover or definition, and neither does any other type reference: the shape a
source declares, a query header parameter's type, the type of a constant, of a
`def` or relationship parameter, of a `def` result or of a VALUES column, and
the type that a conversion in a `def` body names.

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

These requests return no facts for stale or failed analyses, omitted modules,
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
the current snapshot without rechecking or reading files. The server does not
watch external disk changes; project facts refresh when its existing document
notifications cause a new analysis. The
[editor facts contract](spec/lsp-editor-facts-v1.md) defines the exact
availability and client-capability rules.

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

Completion offers one list everywhere in a file: the keywords that current
Pietto source writes, `True`, `False` and `None` included, the builtin types,
the builtin scalar functions and aggregates, and then every name that the
open file writes outside comments and strings, such as its fields, `let`
names, relations and parameters, except the word you are typing. The editor
filters it as you type. The names
come from the file's current text alone, read as words: the server does not
check them, tell a field from a relation, or read other files, and a name that
is spelled like a keyword, such as a field named `order`, is not among them.
The fixed part offers nothing that `pietto check` refuses, such as
`satisfying`, `semi join` or the PostgreSQL extension functions,
and no window function. It never waits for a pending analysis: the server
answers it as soon as it reads the request, which can be after an analysis
that is already running ends. It has no trigger characters. A word that is
both a keyword and an aggregate, such as `first`, appears once as each.

On a development host of VS Code 1.145.2 with default settings and the Pietto
extension, the keywords and builtins alone replaced the editor's word-based
suggestions in a `.pietto` file: the start of a field, `let` or relation name
of the open file had "No suggestions.", while the extension's snippets stayed.
The names of the file are in the list so that they are still suggested. Words
of other open files, which VS Code's word-based suggestions can offer, are
not.

## The Pietto extension for VS Code

For Pietto `0.2.7`, the [extension source](https://github.com/MianliWang/pietto-vscode-extension/commit/15404eac982ddf322accf3d34acde1469e43fdd7)
reads the [vocabulary file](#the-vocabulary-file-alpha) and tests examples
against a trusted compiler checkout. It includes snippets for change
blocks and recursive queries. The [extension CI](https://github.com/MianliWang/pietto-vscode-extension/actions/runs/49889649582)
tested this revision, including the Windows host. The Marketplace
package `0.4.0` predates this work. The server still comes from the
Pietto installation selected by the user.

### Earlier extension checks

The Phase75 acceptance used the Pietto extension for VS Code `0.2.0`, commit
`5484ebdb` of the repository `MianliWang/pietto-vscode-extension`. It starts
`pietto lsp` through `vscode-languageclient` 9.0.1 and sends its setting
`pietto.projectRoots` as the `projectRoots` initialization option. Its
acceptance, which the [Phase75 route](phases/phase-75/route.md) requires, ran
in VS Code 1.145.2 on the batch-1 head `ff1aa713`. The independent extension
has since published newer versions; [status](status.md) records its current
repository state separately from the owner's Marketplace upload. Follow
its repository's installation instructions or use a generic LSP client as
the next section shows. The extension `0.1.0` accepted only Pietto `0.1.2`.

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
  `symbolicNames`; the parser's list adds `INDENT`, `DEDENT` and
  `CONSTANT_NAME` to the lexer's. The lexer's `literalNames` lists only the
  tokens of one literal, so from `TRUE` on its index is not a token type.
- `builtins` holds, each sorted, the built-in `functions`, the
  `specialFunctions`, the built-in `types`, the `aggregates`, the
  `groupTestAggregates` and the `windowFunctions`.
- `schema` is `pietto.vocabulary.v1`.

From `0.2.4` read names from the vocabulary. It carries no lexer or
parse tree. When regenerating fixtures from trusted sources, use the
matching native parser and the development oracle in `tools/parser_oracle`.
For syntax checks use `parse_source(text).diagnostics` or
`pietto check FILE --format json` ([CLI JSON v1](spec/cli-json-v1.md)).

The file is alpha and for the editor extension only: its name, location and
format may change in any release, and its content follows the release's
grammar and catalogs.

## VS Code with a generic LSP client

These steps use a fictional project at `/home/ada/work/harbor-sales` (on
Windows, `C:\Users\ada\work\harbor-sales`) with its `pietto.toml` at that
root.

1. Install Pietto into a Python environment and note the full path of its
   `pietto` command, for example `/home/ada/.venvs/pietto/bin/pietto` (on
   Windows, `C:\Users\ada\.venvs\pietto\Scripts\pietto.exe`).
2. Give `.pietto` files a language id in your user or workspace
   `settings.json`:

   ```json
   {
     "files.associations": { "*.pietto": "pietto" }
   }
   ```

3. Install a generic LSP client extension, for example *Generic LSP Client
   (v2)* (`llllvvuu.glspc`), and point it at the server. With that extension
   the settings are (check the names in the extension's own README if they
   differ in your version):

   ```json
   {
     "glspc.server.command": "/home/ada/.venvs/pietto/bin/pietto",
     "glspc.server.commandArguments": ["lsp"],
     "glspc.server.languageId": ["pietto"],
     "glspc.initializationOptions": {
       "projectRoots": ["/home/ada/work/harbor-sales"]
     }
   }
   ```

   On Windows the root is written as a JSON string, for example
   `"C:\\Users\\ada\\work\\harbor-sales"`.
4. Reload the window. Open `harbor-sales/models.pietto`; its errors, and the
   errors of the project's other modules, appear in the Problems panel.
5. Run only one Pietto diagnostics source for a file. If another extension
   already runs `pietto check` on save, turn that off, or the two sets of
   diagnostics mix.

Any other client that can start a command over stdio works the same way:
the command is `pietto lsp`, the documents are `*.pietto` files, and the
initialization options are `{"projectRoots": [...]}`.
