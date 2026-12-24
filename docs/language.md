# Pietto language

Pietto is a gradual semantic SQL authoring DSL. Its compiler pipeline is:

```text
source -> parse -> analyze -> immutable IR -> selected SQL dialect -> CLI text/JSON
```

Pietto compiles SQL; its compiler and CLI do not connect to a database or
execute SQL ([Execution](execution.md) describes the separate execution API).
Syntax may be broader than the currently supported semantic and backend subsets.
Unsupported combinations fail closed with deterministic diagnostics.

This page is the complete reference. [Pietto style](style.md) shows one
recommended way to write each thing.

| Task | Start here |
| --- | --- |
| Choose a target | [Single files and projects](#single-files-and-projects) · [Feature support](#feature-support-by-target) · [Project contracts](project-package.md#emission-contract-values) |
| Declare inputs | [Types and shapes](#types-and-shapes) · [Numbers](numeric-types.md) · [Sources](#sources-and-relations) · [Parameters](#query-header-parameters-in-explicit-module-projects) |
| Follow the rows | [Single-file JOINs](#single-file-joins) · [Relations](#relation-blocks-and-relation-references) · [Recursive walks](#recursive-relation-lets) · [Collect and unnest](#nested-relations-collect-and-unnest) |
| Compute results | [Expressions](#expressions) · [Aggregates](#aggregates-and-grouping) · [Windows](#windows) · [QUALIFY](#qualify) |
| Reuse definitions | [Inline functions](#inline-functions-def) · [Modules and relationships](#modules-and-relationships) |
| Review SQL | [Change blocks](#change-blocks) · [Rewrite rules](#rewrite-rules) · [Diagnostics and output](#diagnostics-ir-sql-and-output) |

## Source structure

Blocks use a trailing colon and spaces-only indentation. Braces are not block
delimiters, and tabs must not be mixed with spaces.

A line ends at LF, CRLF or a lone CR, and one file may mix them; each counts as
exactly one line end. Every reported position, from parse and indentation
errors through semantic diagnostics in single-file and project commands, has a
one-based line and column, and the column counts characters after the last line
end, so a file with CR endings reports the positions of the same file with LF
endings. No other character ends a line: form feed, vertical tab, U+001C to
U+001E, U+0085, U+2028 and U+2029 are ordinary characters in a comment or string
literal and a syntax error (PIE-P1000) elsewhere, and the leading-tab check
(PIE-P1004) counts lines the same way.

A comment starts with `#` and runs to the line end. `--` starts no comment:
minus signs written together are each a minus, so `amount > 100 -- 50` is
`amount > 100 - (-50)`, a threshold of 150 where SQL would read `100` and a
comment. Each run of minus signs written together reports the warning
PIE-P1009 at its first two, in every command and project that parses source
except `migrate`; write `#` for a comment, or `- -50` for the minus signs.

The single-file `check`, `explain`, and `emit-sql` commands choose the check
mode with `--check-mode loose`, `checked`, or `strict`; the default is
`checked`. The mode sets the severity of two diagnostics: a source without a
shape (PIE-S2303) and a computed projection without an alias (PIE-S2304).
`loose` omits them, `checked` reports them as warnings, and `strict` reports
them as errors. Project commands reject `--check-mode`. Choose the target with
`--dialect`. Single-file `emit-sql` accepts PostgreSQL, MySQL and a
[flat SQLite subset](#sqlite-single-files). Project `emit-sql` also accepts
[DuckDB](spec/duckdb-arrow-route-v1.md#admission). The separate
[`emit-change` command](#change-blocks) accepts all four targets in either
mode.

A file has no header. The older header lines `pietto <number>`,
`mode <mode>`, `dialect <name>` and `encoding <name>`, which warned with
PIE-P1012 from `0.1.9`, are retired as source `is` was: every command and
project that parses source, dependency packages included, except `migrate`,
refuses each one with PIE-P1000 in every check mode. Its suggestion names the
line, as in ``Delete the header line `pietto 0.9`; it has no effect.``; a
`mode loose` or `mode strict` line gets ``Delete the header line
`mode strict`; in a single file pass `--check-mode strict` instead; a project
never applied it.``, and `dialect postgres`, `dialect mysql` or
`dialect sqlite` gets ``Delete the header line `dialect mysql`; it has no
effect; `emit-sql` takes `--dialect mysql`.`` A header line never selected a
language version, legacy spelling or the SQL backend.

To migrate, delete the header lines. `pietto migrate FILE > FILE.new` deletes
each one that has no effect (`pietto <number>`, `mode checked`, `dialect`,
`encoding`; a comment on the line stays) and writes the result to standard
output only. A `mode loose` or `mode strict` line set the check mode of a
single file, so `migrate` refuses it with PIE-P1011 (manual migration): delete
it and pass `--check-mode loose` or `--check-mode strict` to the single-file
`check`, `explain` or `emit-sql` instead. A dependency package with a header
line fails to load until it is migrated and published again.

Top-level declarations are `type`, `enum`, `constraint`, `derive`, `def`,
`shape`, `source`, `table`, and `query`. Shape-typed `relationship` predicates
and explicit-kind module `import` / `export` statements are also top-level forms.

### Layout

Single-line clauses omit the colon; multiline clauses use a colon and an
indented block. For example, `select id, total = sum(amount)` and the following
projection preserve the same item order:

```text
select:
    id
    total = sum(amount)
```

This rule also applies to `group by`, `order by`, `where`, `having` and
`qualify`. An `enum`, `def`, `constraint`, `derive` or relationship predicate
header instead always ends with ':', and a short body may follow it on the same
line: `enum Status: active, suspended`, a `def`, `constraint` or `derive` body
`return expression`, or a relationship predicate body, as in
`relationship oc(o: Order, c: Customer): o.customer_id == c.id`. An enum header
line without ':' is PIE-P1000. A list line may contain several
comma-separated items; a comma outside parentheses cannot continue a list on
the next line. A `where:`, `having:` or `qualify:` block joins its lines with
`and`, preserving each line as one operand:

```text
where:
    status == "paid"
    email like "%@%" and coupon_code is None
```

A block cannot follow content already supplied on its header line. An empty
condition block, or a line starting with `and` or `or`, is PIE-P1000. A new
query-local name uses `let name = expression`; SELECT output naming uses
`name = expression` without `let`.

Parentheses permit line breaks and comments without ending the expression.
Continuation indentation need not match a block, but tabs remain invalid:

```text
where (region == "EU"  # Europe
    or region == "NA")

qualify coalesce(lag(n) window(order by item), 0) > 1
```

There is no backslash continuation. An unclosed `(` is PIE-P1008 at the
innermost open parenthesis, and the rest of the file is not parsed. An indented
first code line is PIE-P1000 (`Unexpected indentation.`); indentation containing
a form feed, vertical tab or Unicode space other than an ordinary space is also
PIE-P1000. LF, CRLF and lone CR follow the position rules above.

Declaration and clause words such as `type`, `source`, `select` and `is` can be
field, output, parameter and scalar-binding names where the grammar permits a
name. `any` and `for` are contextual: `any(value)` remains an ordinary function
call, and `def any(...)` and fields named `for` are not banned. Only the exact
`any(predicate for row in relation)` form introduces an existence binder.
`None`, `True`, `False`, Boolean operators and `window` are reserved in their
expression roles. String contents and comments are never rewritten as keywords.
The words of the retired header lines, `pietto`, `mode`, `dialect`,
`encoding`, `loose`, `checked` and `strict`, are no keywords: each is an
ordinary name, also where only a name may stand, as a declaration's.

### Formatting source

```bash
pietto fmt shop.pietto            # print the formatted source
pietto fmt --check shop.pietto    # exit 1 if the file is not formatted
pietto fmt --write shop.pietto    # replace the file if it is not formatted
pietto fmt --check --project shop # exit 1 if a module is not formatted
pietto fmt --write --project shop # replace each module that is not formatted
```

`fmt` changes whitespace outside tokens and writes three spellings one way.
It never adds or reorders a token, and keeps the text of every comment except
its trailing spaces and tabs. The program stays the same: `check` reports the
same diagnostics apart from their positions, and `emit-sql` writes the same
SQL.

- A string takes double quotes: `'paid'` becomes `"paid"`; a `"` inside it
  becomes `\"` and a `\'` becomes `'`, so the value is the same (see
  [Expressions](#expressions)).
- An `import` or `export` list on one line loses its parentheses and trailing
  comma: `from "m.pietto" import (def pos, source rows,)` becomes
  `from "m.pietto" import def pos, source rows`. A list over several lines
  keeps them.
- An order item loses its `asc`, which is the default: `order by id asc,
  name desc` becomes `order by id, name desc`, in a relation, a window and an
  aggregate call such as `string_agg(name, ",", order by name asc)` or
  `first(x, order by k asc, id)`. When that `asc` began a line inside
  parentheses, the line goes if nothing else was on it, and a comma right
  after the `asc` moves to the end of the last line before it that is not
  blank, unless that line ends with a comment.

The other spelling of each stays accepted with no warning. `fmt` keeps
`table` and `query`, `1_000`, a one-line clause and its block, comparison
chains and every other trailing comma as written. Until the Phase82 freeze,
`fmt` may write more spellings one way; the release notes list each change.

- Blocks are indented by four spaces; a line inside parentheses moves with the
  line it continues.
- Inside a line, no space goes before `,`, `)` and `:`, after `(`, around
  `.` and the `=` of a named type argument, or after a unary `+` or `-` or
  the `@` of an annotation; one space goes after `,` and `:` before another
  token other than `)`, and on each side of `==`, `!=`, `<=`, `>=`, `<`,
  `>`, any other `=`, `->`, `|`, `*`, `/`, `%` and a binary `+` or `-`:
  `def f( x:Int )->Int` becomes `def f(x: Int) -> Int`, and
  `Decimal(9, scale = 2)` becomes `Decimal(9, scale=2)`, as a keyword
  argument is written in Python. Any other gap that holds spaces or tabs
  becomes one space. The gap between two `-` signs, or between a unary sign
  and the sign after it, becomes one space if it holds spaces or tabs and
  stays empty if it holds none, so `a - -b` and `+ +x` stay as they are,
  and `a--b` becomes `a --b`, which keeps its PIE-P1009 warning.
- A comment line takes the indentation of the line that follows it in its
  block; an end-of-line comment is preceded by two spaces.
- Exactly one blank line separates two top-level declarations, one-line or
  not, except that consecutive imports and exports have none between them, as
  in Python. The comment lines at the left margin over a declaration belong to
  it: the blank line goes above them, and no blank line stays among them or
  under them, except that a blank line written under the comment lines that
  open the file stays, so a head comment such as a license stays apart from
  the first declaration. Comment lines at the left margin that no declaration
  follows (after the last declaration or in a file of comments) keep the
  blank lines written among and above them, one at most in a row. Other runs
  of blank lines become one, and blank lines at the start and end of the file
  are removed.
- Trailing spaces and tabs are removed, also at the end of a comment.
- Every line ends with the file's first line ending, a non-empty file ends
  with one line ending, and a leading BOM is kept.

The result is lexed again and must give the same tokens, blocks, code lines,
comments and text apart from blanks and those spellings; when it does not, or
when it would exceed the source size limit, nothing is printed or written and
`fmt` exits 1. A file with parser errors is refused with the diagnostics
`check` reports and exit 1; diagnostics refer to the file as read. `--check`
never writes. `--write` refuses with exit 2, before reading it, a symbolic
link or a file that is not regular. It replaces the file atomically only when
it changes, and then also refuses with exit 2 a read-only file, a file that
belongs to another user, a file that changed after it was read, or a file it
cannot replace. `fmt` has no style options.

`--project ROOT` formats the modules of an explicit-module project
(`schema_version = 2`), the files `check --project` reads, in module order,
each exactly as `fmt` formats one file; it needs `--check` or `--write`.
From `0.2.5` it also formats the root package's modules of a
[package-root project](project-package.md#compiling-a-package-root-project)
(`schema_version = 4`) and never writes a dependency's modules.
`--check` reports `would reformat: PATH`, with the module's project-relative
path, for each module that would change, and then exits 1. When the project
cannot be read, `fmt` reports its project errors and each source over the size
limit (PIE-P1006) as `check --project` reports them, formats no module and
exits 2; a `schema_version = 1` or `3` project is refused as `config_schema`.
When a module has parser errors or cannot be formatted, the diagnostics and
errors of every module are reported, no file is written and `fmt` exits 1.
`--write` refuses with exit 2, before writing any file, a module that is a
symbolic link, and a module to replace that is read-only, belongs to another
user, is not a regular file or is in a directory it cannot write.
It then replaces each module that changes, atomically and in module order, and
stops with exit 2 at the first one that changed after it was read or that it
cannot replace; the modules already replaced stay replaced. It writes no file
that the project does not select. Since `0.1.11`, on
platforms with directory-relative file operations, each source write is bound
to the parent directory of its trusted read: that directory's identity is
recorded at the read, and the write reopens the directory and refuses one with
another identity. No directory stays open between reading and writing. The
opened file identity and original bytes are checked, and temporary files,
replacement and cleanup use the reopened directory. A change detected before
replacement refuses the write; moving the directory at the final operation
cannot redirect the write to another directory.
This guarantee starts at the trusted read, not directory discovery. Platforms
without those operations, including Windows, retain the path-based fallback
with an opened-source identity check; it does not eliminate every directory
race. Formatting remains a sequence of per-file replacements, not a
whole-project transaction.

### Migrating old source

The public parser uses modern spelling by default. Retired spellings receive
PIE-P1000 before AST normalization; its message states the located rewrite,
which JSON output also carries as the diagnostic's suggestion. The
private legacy reader exists for diagnostics and migration, not as another
public compiler mode. The retired `pietto NUMBER` header line selected nothing
(see [Source structure](#source-structure)); there is no
syntax-selector flag or required new header number.

```bash
pietto migrate old.pietto > migrated.pietto && pietto check migrated.pietto
```

`migrate` reads its input without changing it and writes one complete UTF-8
source to stdout only after the result passes the modern parser. It preserves
untouched comments, strings, line endings and a leading BOM. It emits diagnostics
and no partial source when migration needs a decision. It does not validate SQL
backend capability or access a database.

`semi join name on predicate` and `anti join name on predicate` become
`where any(predicate for name in name)` and `where not any(...)` in place: the
JOIN's name binds each row in the unchanged predicate. Before a later JOIN the
WHERE filters at the same point; as the last JOIN it becomes the relation's
WHERE. R2 refines a test in either position as the semi or anti JOIN it
represents when it is alone or AND-composed with other filters. A test under
`or`, over a captured let, or whose predicate reads another block remains
`PIE-R1004` at `save_recoverable` or `recover` (see [execution](execution.md)).
A semi or anti JOIN needs manual migration
(PIE-P1011) when it has no `on`, when lets or a WHERE follow it as
the last JOIN, when the new binder would hide another meaning of its name from
the predicate (the relation of an inner `any(... in name)`, the name alone,
such as an input field of that name, or the FROM input or another JOIN of that
name), and when it is written with `as`, which is an old JOIN binding (below);
0.1.4 wrote every semi and anti JOIN with `as`. The PIE-P1011 of such a JOIN
names its rewrite, such as `where any(predicate for o in orders)` for
`semi join orders as o`. An enum header line without
':' gains it. A source that mixes retired spelling with modern spelling that
`migrate`'s reader of old source cannot read, such as `T | None`, is migrated
by the same rules, except that each of its bare types needs manual migration
(see the nullability rules below); modern spelling that this reader also
reads, such as `source name: Shape = ...`, does not count.

In older source an ungrouped ORDER BY key written as one name alone, where a
SELECT output of another value (a selected window result included) had that
name too, read the input field of that name over a known input row, and over
an unknown row its SQL named the key alone, which the database reads as that
output (see the name rule after `select` in Sources and relations). Where the
FROM input is a source of the same file whose shape, also declared once in
that file, has that field, `migrate` qualifies the key with the FROM name
(`order by order_lines.quantity`). It keeps the key where that source has no
shape or the shape lacks the field, keeps a `let` name and an output of that
same field, and refuses the key with PIE-P1011 over JOIN inputs or any other
FROM input, whose row is not syntactic. A source that the modern parser
accepts, or that also uses modern spelling the old reader cannot read, keeps
every key as written, and `check` reports a key that is still ambiguous.

Old source-bound relationships and `JOIN ... AS ...` require an explicit review
of source and row identity. Unsupported conversions and a legacy Float cast
that would become a call to a same-named callable also require manual migration.
A named window declared after `select` moves, whole lines and their comments
included, to the end of its lets, just before `where`, `group by` or `select`;
since windows now share the let namespace, a window named like a `let` of its
table or query (a value, an input alias, a legacy `let:` binding or a relation
let), or like an input relation or field of its body that a `let` cannot take,
needs manual migration (PIE-P1011) instead. `migrate` knows the fields only of
an input declared in the same file; `check` refuses any other such name.
A source valid under both syntaxes is refused when its interpretation differs:
for example `True`, `False` or `None` as old identifiers versus new literals,
or `return (x)` as an old call to a function named `return` versus a new return
statement. PIE-P1011 reports every relevant occurrence in source order. A form
that proves the whole accepted source is modern, such as source binding with
`=`, prevents this false ambiguity; a numeric header does not. A modern file
that remains genuinely ambiguous can therefore still need manual confirmation
when passed to `migrate`.

Nullability migrates to the two modern states: `T not null` becomes `T`,
`T nullable` becomes `T | None`, and a bare `T`, whose nullability 0.1.4 left
unknown, becomes `T | None`, so migration never adds a claim that a value is
not None. The base type of a `type` alias stays bare, as 0.1.4 never gave an
alias's nullability to the values that use it, and a `nullable` alias is
PIE-P1011, as a modern alias cannot include None. In a source that the modern
syntax also accepts, or that mixes retired spelling with modern spelling that
`migrate`'s reader of old source cannot read, such as `T | None` (not
`source name: Shape = ...`, which it reads), `migrate` cannot tell which
syntax a bare type was written for, so each bare type outside an alias is
PIE-P1011 and never gains `| None`, as 0.1.4 reads it as unknown and the
modern syntax as never None:
``Bare type 'Int' needs manual migration because 0.1.4 reads it as unknown
nullability and modern syntax as never None. Write 'Int | None' where a value
may be None; a source already written in modern syntax needs no migration. No
migrated source was emitted.``

## Single files and projects

`check FILE`, `explain FILE` and `emit-sql FILE --dialect ...` read one file.
A table or query with an explicit `from` may name additional inputs
with `let`, and may use supported INNER, LEFT, RIGHT, FULL and CROSS JOINs,
`any` and `not any` filters before a later JOIN, row-scalar expressions,
relationship predicates and Boolean `any` values.
JOIN availability still depends on its actual inputs, condition and target;
parsing a form is not a promise that every combination emits. Single-file
`check` and both PostgreSQL and MySQL `emit-sql` support these JOINs within the
[single-file JOIN limits](#single-file-joins). Single-file
`explain` refuses each JOIN relation with PIE-I1000 at stage `ir`: Semantic
Metadata Artifact v1 describes one input per relation. Its JSON envelope stays
unchanged. Single-file `check` and PostgreSQL emission also accept
[typed VALUES and local relations](#typed-values-and-local-relations-in-a-single-file).

Single-file SQL emits each table and query as its own statement. A statement
that reads a table or query of the same file, with `from`, a JOIN or
`any(...)`, also an `any(...)` that only its QUALIFY or the ORDER BY after it
reads, defines it, and each table or query that one reads, as a CTE named
after it (`WITH "active_users" AS (...)`), each after the ones it reads, so the
statement runs without that relation in the database; a CTE's body is that
relation's own statement without its `WITH`, except that each unaliased output
(PIE-S2304) takes a private alias `__pietto_column_<n>`, so no read of a CTE
column binds to the name the database would give it. A statement that reads
such a relation by a name it gives no output, such as `lower` for an unaliased
`lower(email)` over a source without a shape, whose fields a check cannot know,
is refused with PIE-B1000 at the reading relation: alias the output, as in
`lower = lower(email)`, and read that name. A CTE takes the place of a
table named without a schema in the CTEs after it and in the statement's
SELECT (MySQL compares the names case-insensitively), so `emit-sql` refuses a
statement with PIE-B1000 when it reads such a table there: read the table
with its schema, or rename the table or query. MySQL emission also refuses a
statement with two CTEs whose names differ only in case, a CTE or QUALIFY
derived table with two outputs whose names differ only in case, and a JOIN
statement with two input or `any` aliases whose names differ only in case:
MySQL compares table aliases without case on a server that keeps its table
names in lowercase (`lower_case_table_names`), which `emit-sql` cannot see.
A statement that
reads a table or query whose own SQL is refused is refused with the same
reason. An explicit-module project also emits the relation it reads as a CTE.

An explicit-module project (`schema_version = 2`) additionally provides module
imports/exports, set operations, wider DISTINCT support, relation blocks
with `capture`, query header parameters, `generate_series`, and the existing `exists`,
`scalar` and `in` relation reads within their documented scopes. Project SQL
emission selects one table or query, one dialect and an emission contract.
LEGACY_FLAT keeps its existing narrower availability; modern spelling does
not widen that project mode. A package-root project's commands
(`check --project`, `emit-sql --project`, `explain --project` and the editor)
check package modules as explicit modules, `collect` and `unnest` included.
Single-file commands refuse the
project-only forms with an ERROR: PIE-S2334 for other DISTINCT forms and set operations
(at the FROM or JOIN for a set-operation input), PIE-S2345 to PIE-S2352 for
unavailable relation blocks, header parameters, unavailable VALUES bodies,
relation reads, `capture` lines and table functions, and PIE-S2801 for
`collect` reads and Unnest lets.
Only an explicit-module project reads import and export statements: a
single-file command reports each one as a PIE-S2708 WARNING (`Module import
is resolved only by check --project ROOT, in a schema_version = 2 project`),
so an editor can check one module file alone, and a LEGACY_FLAT project check
reports each one as a PIE-S2708 ERROR that asks for `schema_version = 2`.
In a single file a name that only an import gives is unknown, such as PIE-S2301
for a relation. A project message that says to emit from a single file
therefore says what a single file refuses: a source that reads an imported
name, or has one of the project-only forms above, has no such way.

A single-file table or query can use `select distinct` on direct columns
of one typed source. PostgreSQL, MySQL and SQLite admit `Int`, `Bool`,
`Text` and `Float`. PostgreSQL and MySQL
also admit `Decimal`, `Date`, `Timestamp` and `UUID`. MySQL SQL writes a
`select distinct` with a `Float` column as a GROUP BY of its columns
([MySQL's `Float` keys](#mysql-float-keys)).
Use the source's comparison rules, including its text collation.

The columns may be nullable, qualified or renamed. For example, after `from orders`,
`select distinct customer = orders.customer_id` can be followed by
`order by customer` and `limit 10`. After WHERE and projection, equal
visible rows count once, including repeated NULLs. ORDER BY then reads
visible columns or their aliases and LIMIT applies last. A hidden column
or a computed ORDER key gives PIE-S2340 at that expression. An alias
that makes the key ambiguous still gives PIE-S2102.

This form excludes JOIN, LET, grouping, windows, QUALIFY, SATISFYING,
computed projections and reads of another table or query of the file.
Other single-file DISTINCT forms remain PIE-S2334.
A LEGACY_FLAT project keeps PIE-S2334 for
every DISTINCT. Other project-only forms open to single files one at a
time, each by its own decision.

A LEGACY_FLAT project (`schema_version = 1`) checks no JOIN and no `any(...)`
of the current syntax. Each JOIN, of any kind and whatever its target, is one
PIE-S2334: at its `on`, a relationship call such as
`on OrderCustomer(orders, customer)` included, or at the JOIN when it has no
`on`, with the text
``JOIN customer: a schema_version = 1 project has no JOIN in the current syntax; set schema_version = 2 to check it.``.
Each `any(...)`, before a JOIN or after it, nested or not, in any clause, is
one PIE-S2334 at the `any(...)`, with the text
``any(...): a schema_version = 1 project has no any(...) in the current syntax; set schema_version = 2 to check it.``.
They come in source order, also in a relation whose other diagnostics such a
project omits. 0.1.4 refused this spelling of JOIN and `any(...)` with
PIE-P1000, so this refusal removes nothing that 0.1.4 accepted. The
relationship JOINs that 0.1.4 checked in such a project
(`inner join customers as customer`, a JOIN `via` a relationship and the other
forms written with `as`) are therefore no longer available. Rewrite each as a
`let` and a JOIN with `on` (`let customer = customers`, then
`inner join customer on OrderCustomer(orders, customer)`; `migrate` reports
each old JOIN with PIE-P1011), then set `schema_version = 2`; in a project of
several files, add the imports and exports its modules need, a relationship
included (`from "models/a.pietto" import relationship OrderCustomer`; see
[project and package](project-package.md#schema-compatibility)).

| SQL concept | Pietto source |
| --- | --- |
| Named query block / derived table | `let name:` with an indented body, then `from name` |
| Row input alias | `let buyer = customers`, then `left join buyer on ...` |
| Correlated existence value | `any(predicate for row in relation)` |
| Semi / anti join (`WHERE [NOT] EXISTS`) | `where any(...)` / `where not any(...)`; before a later JOIN it filters at that point |
| Existing whole-relation existence read | `exists name` in an explicit-module project |
| Membership subquery | `value in name`, with one output column |
| Scalar subquery | `scalar name.column` |
| Set combination | `union all a, b`, with an explicit quantifier |

A successful `check` does not prove IR or SQL capability. When completed
single-file facts already show that SQL emission will refuse a relation,
`check` also reports PIE-S2385 WARNING at the cause. PostgreSQL and MySQL
emission both refuse a RANGE frame offset; an effective `ignore nulls` or
`from last` modifier; a FULL JOIN `on` conjunct, a relationship call read as
its body, that is not an equality (`==` or `same_value`) between an `Int`
field of the target and one of an earlier input (such as `a.id == b.id and b.kind == "x"`,
`a.id < b.id`, `True` or an `or`); and a FULL JOIN after a `where any(...)`
or `where not any(...)` that no RIGHT JOIN takes into its `on`. In a relation
whose FROM does not end at a `mysql.table` source, `check` also warns for an
untyped all-None output read by another relation or by the relation's own
QUALIFY (through a derived table, which PostgreSQL types as text), an
operator whose
operands are all `None` (`None + None`, `-z` for `let z = None`), a CASE,
`coalesce` or `nullif` of only `None` values that an operator, a condition, a
numeric or temporal function or a comparison with a non-Text value would
read, a `Float(...)` or `Text(...)` of a value not known to be `Int` (other
than one that reads a field of unknown type, such as `Text(x + 1)` over a
source without a shape), a `count` of a field typed by a shape, a
`substr` index or `ntile`, `lag`, `lead` or `nth_value` integer literal
outside PostgreSQL's 32-bit range, and a CTE that would hide a table, named
without a schema, that the same statement reads. MySQL emission emits an
untyped all-None output that another relation reads, but refuses one read
after a FULL JOIN, which carries only fields of a builtin type, and `check`
does not warn for that. A relation with an error
gets none of the warnings that follow its expressions or its CTEs. The warning
does not change the command's exit status or attempt SQL emission.
Single-file QUALIFY is typed and lowers after the window stage. PostgreSQL and
MySQL emit it through a private derived-table filter, retaining only visible
selected outputs and applying relation `order by` and `limit` after the filter.
MySQL may merge a CTE whose windows sit in such a derived table into each
read and run those windows once per read, where a window whose order has ties
may pick different rows each time, so a MySQL statement that defines a QUALIFY
relation as a CTE ends that CTE, when it has no `limit`, with
`LIMIT 18446744073709551615`, MySQL's largest, which keeps every row and makes
MySQL materialize the CTE once, as PostgreSQL computes a WITH query once. A
single file has more such forms for MySQL; see
[Relations of a file on MySQL](#relations-of-a-file-on-mysql).
Both backends
refuse unsupported navigation modifiers such as `ignore nulls` and `from last`;
MySQL also refuses GROUPS frames with an offset bound and EXCLUDE CURRENT ROW,
GROUP or TIES, and PostgreSQL the EXCLUDE TIES frames that it misreads
([Windows](#windows)). MySQL writes an offset-free GROUPS frame as the same RANGE frame
and leaves out an authored EXCLUDE NO OTHERS, which excludes nothing. Over a
Text order the column's collation decides which rows are peers, so under a
case-insensitive one, such as MySQL 8.4's default, `'a'` and `'A'` are peers
on MySQL and not under PostgreSQL's default collation. Both
backends refuse the FULL JOIN cases described in
[Single-file JOINs](#single-file-joins). PostgreSQL also refuses a table or
query that another relation of the file reads with `from` or as a JOIN input
when one of its outputs is `None` itself, such as `v = None`, a `let` name
bound to `None`, or a conditional or `coalesce` whose every value is such a
`None`, as PostgreSQL would give the reader a `text` column where Pietto has
no type (PIE-B1000). A source connector must match the
selected backend. PostgreSQL's untyped NULL restrictions and the project
physical-carrier requirements described below remain in force. Only emission
for the selected target establishes that a source can emit for that target.

A project relation without a JOIN input of its own whose SELECT output is
NULL of no type by NULL propagation (a `None`; a sign or arithmetic with such
an operand; a conditional or `coalesce` whose every value is such a value),
such as `o = None`, `-None`, `None + None` or `amount + (-None)`, completes as
in a single file, its output of unknown type, and so does one whose output has
a type of its own and reads such a value, also through a `let` name, as
`same_value(coalesce(None, None), amount)`, `coalesce(None, None) == amount`
or `n is None` after `let n = None`, its output of the type a single file
gives it (`Bool`); with a JOIN input of its own, only a typed output that
reads such a value directly completes, and in a `select distinct` relation
an output of no type does not complete (bare PIE-S2333, where a single file
refuses `select distinct` with PIE-S2334). The relations that read a typed
output report their own errors (an invalid LIMIT, an unknown field). One
that only tests an untyped output in WHERE (`where o is None`) completes too
and reports its own errors as a single file does, an invalid LIMIT among
them; one that selects or passes it through (`z = o` or `o`) completes too
and reports its own errors as a single file does, except an invalid LIMIT
(PIE-S2307), for which it still reports the bare PIE-S2333 instead; and a
relation with a JOIN input of its own whose output has no type, or reads
such a value through a `let` name, still fails with the bare PIE-S2333,
where a single file accepts it. Project SQL refuses such an output
(PIE-B1003 `expression_evidence_missing`). A relation that computes
with, groups by or aggregates an output of unknown type it reads, or reads
its relation as a JOIN input, still fails closed with the bare PIE-S2333,
and so does one that reads as a JOIN input a relation whose typed output
reads such a value through a `let` name, a relation with a Collect read
beside such an output, and one whose output has no type but is not always
NULL, because such a NULL stands beside a typed value in a function call
other than `coalesce` (`abs(amount + (-None))`), a `coalesce` with a typed
value (`coalesce(-None, amount)`), an `in` list (`(-None) in (1, 2)`) or an
`and`/`or` (`(-None) and True`), or whose output is only a `let` name bound
to such a value (`o = m` after `let m = amount + (-None)`), outputs a single
file completes with no type. An explicit-module project check warns at each
such output that completes in a relation without an error and without a JOIN
input of its own, also when a JOIN or `union all` reads the relation,
PIE-S2385 ``Project SQL emission is unavailable because `o` is an untyped
all-None output; ...`` (``... because `o` reads an untyped all-None value;
...`` for a typed output), at the output of the relation that computes the
value (not at the output of a relation that selects or passes it through, as
`z = o`), where a single file warns at the untyped value itself, as a single
file warns where its SQL emission refuses one; unlike a single file, it also
warns at such an output that nothing reads, since project SQL refuses every
one. A typed output that completes in a relation with a JOIN input of its own
gets no warning; project SQL refuses it the same way.

### Statements too large for the server

PostgreSQL and MySQL refuse some statements for their size, and others use
up the server's memory. `emit-sql` refuses such a table or query in both
modes, by counting the SQL that it has written. A single file reports PIE-B1000
for that relation and keeps the other artifacts. A project reports PIE-B1007,
or PIE-B1005 for the windows of one SELECT.

| At most | Target | What counts |
| --- | --- | --- |
| 100,000 expression nodes | PostgreSQL and MySQL | The column reads, operators and calls of one expression, or those that relations merged into one SELECT add to it |
| 64 SELECTs inside one another | MySQL | The statement's own SELECT and one more for each relation that is read through another, as well as for each subquery |
| 127 windows in one SELECT | MySQL | Inline windows and the named windows that the SQL defines |
| 30,000 SELECTs | MySQL | The SELECTs of a relation once for each read of it, with each JOIN as ten |

A server does not keep most relations apart. It writes their computed columns
into each read of them, so a value that each step of a chain reads twice
doubles at every step. After 15 tables that each select `v = coalesce(v, v)`
the value has 65,535 nodes, and a 16th is refused. The SQL of `round` of a
Float holds its operand five times, so a chain of `v = round(v * 1.5)` stops
after six, and after five in a MySQL project. MySQL SQL reads each operand of a
Float `*` or `/` that has [a guard](#mysql-float-arithmetic-cell) three or four
times, so there a chain of `v = v * w` stops after eight steps, one of
`v = v / w` after seven, one of `v = v * w * w` after five and one of
`v = v * w * w * w` after four, as one of `v = round(v * w)` does. Such a chain
grows least as one expression, which emits with some 50 operations in a project
and 180 in a single file; there it can also be `let`s of one relation, of which
70 and more emit, but only five that round. MySQL's `lower` and `upper` in a
single file hold theirs seven times, so a chain of `v = lower(v)` stops after
five and one of `v = lower(upper(v))` after two; in a project `upper` of a
column holds the column four times, and `v = upper(v)` stops after six. That of
`add_months(d, n)` counts as about 30 nodes and `d` once, but `n` three times
on PostgreSQL and five times on MySQL, so a chain of
`v = month(add_months(d, v))` stops after seven on PostgreSQL and after five on
MySQL. A subquery that such a value holds counts as 100 nodes on PostgreSQL. In
a project each `let` that computes a value, and each `where`, is a step like a
table of its own. PostgreSQL also copies the value that `a <= v <= b` tests,
and that of `v in (a, b)` once for each option that reads a column and once for
all the others, so `v = 1 if 0 <= v <= 10 else 2` doubles at each step there.
MySQL computes the first argument of `nullif` twice, the guard of a
[`Float` `/`](#float-division) holds its dividend four times, and a single file
writes the text of a MySQL `lpad` three times, or four where the width is no
literal of at most 256.

A step with GROUP BY, an aggregate, DISTINCT, a window or LIMIT stays apart,
and its columns count as one node each in what reads them. A filter on such a
column still goes below the step, except below a LIMIT or where it tests an
aggregate. It goes below a window only where it tests a key of the PARTITION BY
of every window of the step. It goes into each operand of a set operation, so
it counts once for each, but on PostgreSQL not into an `except` and on MySQL
only into a `union` or a set of [rows with a Float](#mysql-float-sets), where a
filter on the Float itself stays above. On the nullable side `t` of an outer join it stops at the
join, unless the query makes the join an inner one: a test such as `t.v > 1` or
`not (t.v is None)` does, and so do an inner join on `t` after it and a
`where any(...)` that tests `t`. As each server simplifies some tests first,
the count leaves the join outer only for these. On PostgreSQL: `t.v is None`
under no operation but `and` and `or` (not under `not`, `==` or `in`),
`coalesce(t.v, x)` with an argument after the first that is not `None`,
`a if c else b` where each condition is one test or comparison of columns of
`t` and unsigned number or text literals, and an `or` with `t.v is None` as an
operand. On MySQL: `t.v is None` that no `not` takes, `coalesce`, `nullif`,
`same_value`, `a if c else b` and the functions whose SQL is a CASE beside an outer
JOIN, `lpad` and `round` of a Float. PostgreSQL also
keeps a relation apart that the statement reads more than once. MySQL writes it
again for each read, so its SELECTs double where each step joins the one before
to itself, or reads it in a FULL JOIN, whose SQL holds both inputs twice.

A statement below the limit can still be too much for PostgreSQL's JIT compiler.
The server uses it by default for a statement whose cost it estimates as high, as it
does for a long chain over a few thousand rows. While it compiles it obeys neither
`statement_timeout` nor a cancel. Its time grows with all that the statement computes,
[counted in nodes](execution.md#jit-of-postgresql). On PostgreSQL 18.7 one statement of
about 4,000 nodes took 7 s, one of 16,000 34 s and one of 41,000 more than 3 minutes, with
2.1 GB of memory. `postgres_rows` and `postgres_adbc` therefore turn JIT off for a statement
of more than 1,350 nodes. With JIT off the server obeys the timeout again: on PostgreSQL
18.6, 14 steps of `v = 1 if 0 <= abs(v) <= 10 else 2` took 8 to 10 s, with at most 0.4 GB,
and sometimes timed out. If you run the SQL of such a statement yourself, run
`SET jit = off` first. Some smaller statements
[compile for long too](execution.md#jit-of-postgresql), such as those over a table of many
partitions. Do the same for them, and set it for the account that the two routes use
(`ALTER ROLE reader SET jit = off`).

Read a repeated value once, aggregate between the steps, or store one of them
as a table to split the query. DuckDB does not repeat relations in this way
and SQLite SQL reads no other relation, so neither has these limits.

### Relations of a file on MySQL

MySQL 8.4 merges a CTE into the relation that reads it unless the CTE has
grouping, DISTINCT, LIMIT, windows or an output with an `any` that reads, or
stands beside, a column of its row that is not a constant, and then misreads
some of the CTE's columns. It also misreads a CTE that it keeps, when a
statement reads it more than once. For the shapes below, which MySQL may refuse,
answer with other rows than PostgreSQL or lose its connection over, the SQL takes
these forms, also in a statement of such a shape that MySQL would read right;
other statements keep the plain SQL:

- **`MIN(key)`**, for a `Text` key `MIN(ANY_VALUE(key))`, in a `having`. It is
  the key, as every row of a group has the same one. MySQL would not find the
  key, or would read it from another row, where the key is a computed column of
  another relation and the query selects it under another name, only inside an
  output or beside an aggregate, and where two keys have one column name.
- **The key with its relation's name** in GROUP BY, ORDER BY and windows, where
  MySQL would take an output of the same name for it. Where the other relation
  reads a table of that name too, the query reads its own as `__pietto_input`,
  or the first of `__pietto_input2`, `__pietto_input3`, ... that is free.
- **`COALESCE(t.id, t.id) IN (1, 2)`** for `t.id in (1, 2)`, or `not in`, with
  two or more options and a column of the query's own row before the `in`,
  within an `any` that stands in a GROUP BY key, or in a `let` whose `min` or
  `max` a query with `group by` takes. With
  `let z = any(t.id in (1, 2) and r.b > t.b for r in u)` and
  `let n = 1 if z else 0`, these are `group by z`, and `max(n)` beside
  `group by t.k`. With an index on `u.b`, MySQL 8.4.12 and 8.4.13.1 can lose the
  connection over the plain column. The form is the same test and costs no
  index, as MySQL finds no row of `u` by it. A `Float` column that has its [sum
  with zero](#mysql-float-equality) there, `t.x + 0.0`, keeps that, which is no
  plain column either. A project computes such a key or value in a relation of
  its own and keeps the plain column.
- **`LIMIT 18446744073709551615`** at the end of a relation whose column MySQL
  would compute for a row that an outer JOIN may leave out, where the column is
  `None`. Such a column is a constant, such as `seen = True` or `-1`, or has a
  value where its fields are `None`, such as `coalesce(v, 0)`. A relation that
  reads it, at once or through relations that MySQL merges, or in an `any` over
  such a relation, keeps the plain SQL only where it reads it in one of the ways
  that MySQL 8.4.12 was seen to read right:
  - as a whole output, GROUP BY, ORDER BY or window key, or condition;
  - under `is None` or `is not None`, as the argument of an aggregate, but for
    `min` and `max` of a `Date` or `Timestamp`, or of a window function other
    than `min` and `max`;
  - but for a `Date` or `Timestamp`, compared with a literal, ordered against
    another column, in an `in` with two or more options or in `same_value`, or
    within arithmetic, a function, a CASE, a cast, `not` or a range;
  - compared by equality, also by an `in` with one option, with another
    column, but for a constant or a `Date` or `Timestamp`.

  Any other read ends the relation with the line, among them a computed key,
  such as `x.one + 0` or an aggregate, a `min` or `max` window, which MySQL may
  take from the first row of the window where its ORDER BY key is the same
  expression, a constant within an `any`, and in a condition, also that of an
  `any`, a constant over other constants, such as `-1`, or a column that a
  relation between computes from one, such as `coalesce(m.low, 0)` for
  `low = -1`. So does one of two GROUP BY or ORDER BY keys
  that MySQL takes for one, as they are the same constant or the same
  expression after the merges, where the outer JOINs may leave out the row of
  one and not that of the other: `one` and `two` after
  `one = coalesce(s.email, "none")` and `two = s.mail`, where `s` computes
  `mail` as `coalesce(email, "none")`. Two different `Float` keys of PARTITION
  BY, of one window or of two, count as such keys too, as the SQL
  [writes them as sums](#mysql-float-keys). A column of the second kind as a key of
  a grouped or windowed relation, or an expression over it as such a key, whose
  reader tests it, in a condition of its own or in that of an `any`, gets the
  line at the end of that relation, or of the derived
  table of its QUALIFY or FULL JOIN, where MySQL would push the test. A
  relation whose outputs with an `any` read no column of its row but constants,
  such as a column `one = 1` of the relation that it reads, counts as one that
  MySQL merges, as MySQL does, but for a constant that it reads through the
  derived table of its FULL JOIN, which MySQL reads as a column of that table.

  A column that is `None` where its fields are, such as `Text(v)`,
  `v in (1, 2)`, `lower(u)` or `lpad(u, 4, "x")`, needs no LIMIT, and neither
  does a relation whose left-out rows a condition removes: a conjunct of the
  WHERE, or of the ON of a later inner JOIN, of that relation or of a relation
  that reads it through merged ones, that is `None` without the row, such as
  `p.city == "c34"` or `p.city is not None` for a stored column `city`, makes
  MySQL join it as an inner JOIN. One that is `None` only through a function or
  form whose SQL is a CASE, COALESCE or NULLIF does not, and the line stays:
  `lpad`, `round` of a `Float`, `coalesce`, `nullif` and `a if c else b`, in the
  conjunct itself or in a relation's column that it reads, such as `p.name == "a"`
  for `name = coalesce(title, "a")`. The line also stays
  where the conjunct is `None` only as the rows of two tables are missing
  together, such as `p.city != "x" or p.code != "y"` where the relation joins
  the table of `code` to that of `city`. A reader's conjunct does so only for the
  reader's own reads: a read in the relation itself, and the test of a key that
  MySQL would push into a grouped relation, keep the line. It also comes in
  places where MySQL reads right, among them a constant
  compared with a column by `!=` or under `not`, a test of a column that a
  relation computes from `-1` where MySQL finds the same answer for the row that
  is left out, and two keys that are the same expression of two rows of one
  relation, such as two JOINs of it.
- **`COALESCE(key, key)`**, which is the key, where a statement reads a relation
  that MySQL keeps, such as one with grouping, a limit or windows, more than once
  and compares that column by equality. MySQL would take the hash index that it
  builds for the equality for a sorted one. The form is one more key of GROUP
  BY, or the key of ORDER BY in a query with `limit`, where MySQL may know a row
  of the query beforehand, as the query or a relation that MySQL merges into it
  compares a column with a constant by equality or it reads a relation of at
  most one row, or where the other keys are such keys, keys equal to one or
  constants and the query has no JOIN or has a `limit` whose ORDER BY keys are
  columns; and for the top rows or groups of a query with `limit` the first
  such key whatever the other keys are. The column is an operand of the form
  where a condition compares it with another column by `<`, `<=`, `>`, `>=` or
  `!=`, reads it in a range of columns or tests it with `is not None`, and
  within an `any` also where these read no other column. GROUP BY also has it
  beside a window where its only aggregates are `count_distinct` and it has no
  JOIN, as MySQL may count each as 0 there.

The same LIMIT ends a relation, or a derived table `__pietto_chain`, with
[an outer JOIN or a `not any` filter beside another JOIN](#mysql-relations-with-an-outer-join-and-another-join)
that MySQL would run once per row of its reader, or with a JOIN
[beside a LATERAL table](#mysql-joins-beside-a-lateral-table), which can end in
`HAVING TRUE` as well.

MySQL computes a relation that ends with that LIMIT as a whole before the query
reads it, without the indexes of its tables. If the query needs few rows of a
large relation, filter the relation itself.

### Top-level constants

A single file, or a module of a project with explicit modules, may declare a
constant at the top level:

```pietto
cutoff: Date = "2024-01-31"
```

The name is a plain name (not a keyword or soft keyword), the type is exactly
`Bool`, `Int`, `Float`, `Text`, `Date` or `Timestamp` (never `| None`, no
`Decimal` yet), and the value is one literal of that type: `True` or `False`;
an integer from -9223372036854775808 to 9223372036854775807, or a number with
a decimal point for `Float`, optionally after a minus sign; a Text literal;
for `Date` the Text literal `"YYYY-MM-DD"` from 1000-01-01 to 9999-12-31 and
for `Timestamp` `"YYYY-MM-DD HH:MM:SS"` with up to six fractional digits from
1000-01-01 00:00:00 to 9999-12-31 23:59:59.499999 (the civil Timestamp
interval). Anything else, `date(...)`, `Float(...)`, `None` or arithmetic
included, is PIE-S2391; a repeated constant name is PIE-S2001.

A bare name equal to a constant reads it anywhere a value is read: WHERE,
lets, SELECT items, `def` bodies, `any(...)` predicates, JOIN conditions,
`limit`, function arguments. A source's connector is not such a place: what
a source reads is part of its identity, so `postgres.table(name)` with a
constant `name` is PIE-S2391. Each read is the constant's literal at the
read, typed as declared: a `Date` constant is a `Date` (so `year(cutoff)` and
`date_of(at) == cutoff` work, and comparing it with a Text field is a type
error), and single-file PostgreSQL and MySQL SQL write it as
`DATE '2024-01-31'` / `TIMESTAMP '2024-01-31 08:30:00.250000'`. MySQL writes
a `Timestamp` with all six fractional digits, also when they are zero
(`TIMESTAMP '2024-01-31 08:30:00.000000'`), because it types the literal by
its digits and a `Timestamp` field is a `DATETIME(6)`; PostgreSQL writes
them only when they are not zero. `Bool`, `Int`, `Float` and `Text` reads
emit exactly the literal written. A constant changes only SQL bytes,
never a semantic fact. `explain` shows each read after substitution: a
projection that only reads a constant is a `literal` of the declared type. So
that a name has one meaning, a constant named like any other name declared in
the file or module (definition, field, parameter, let, output, window, binding,
import)
or like a built-in function (`lower`, `count`, `Float`, ...) is PIE-S2391; a
constant alone is never a GROUP BY or ORDER BY key (a key computed from one is
checked as the same key written with the literal), and a SELECT item that
only reads a constant names its output (`as_of = cutoff`).

`--set NAME=VALUE` on `check`, `emit-sql` and `explain` (repeatable) changes
one constant for that run; project commands take it too
([Constants in projects](#constants-in-projects)). The VALUE is read as a literal of the declared
type, never as source text: `True`/`true`/`False`/`false`; digits with
optional `_` and a leading `-` (`Float` needs a decimal point, and an `Int`
lies from -9223372036854775808 to 9223372036854775807); any UTF-8
text for `Text` (no quotes); `YYYY-MM-DD` and `YYYY-MM-DD HH:MM:SS[.ffffff]`.
The SQL is byte-identical to writing the value in the file. `--set` never
decides whether the file is valid: an initializer that is not one literal of
its type keeps its own error (PIE-S2391, or PIE-S2387 for `now()`). Usage errors
(exit 2): a name set twice, a name no constant declares, and a value that is
not a literal of the type; `migrate` and `fmt` take no `--set`.

A top-level line is a constant when it starts with `name:` and holds an `=`
outside parentheses; any other top-level line parses as it did before
constants existed.

A single-file query header parameter is PIE-S2346, whose message points to
constants. A `schema_version = 1` project has no constants: each one is
PIE-S2392, which points to `schema_version = 2`.

#### Constants in projects

In a project with explicit modules (`schema_version = 2`, or `4` for a package
tree) a constant means what it means in a single file, and each module declares
its own. A module exports a constant and another imports it as they do a
`def`, with the kind `constant` on the item:

```pietto PIE-S2708
export constant cutoff, constant page_size

cutoff: Date = "2024-01-31"

page_size: Int = 50
```

```pietto PIE-S2708 PIE-S2102 PIE-S2307
from "limits.pietto" import constant cutoff as since, constant page_size

shape Order:
    id: Int
    placed: Date

source orders: Order = postgres.table("app.orders")

query recent:
    from orders
    where placed >= since
    select:
        id
    order by id
    limit page_size
```

- The importing module reads the value under the name that its import binds.
  A re-export chains as any other, and a package imports a constant that a
  module of a direct dependency exports. A constant that is not exported stays
  private to its module; a `def` or relationship that another module imports
  still reads the constants of its own module.
- An imported name follows the rule for the names of constants, in the
  importing module. One that equals a top-level declaration or another import
  there is PIE-S2706 at the import item, as for a `def`; one that equals a
  field, parameter, let, output, window or binding there or a built-in function
  is PIE-S2391 at the import item.
- A constant, declared or imported, may not have the name of a column that an
  import of a type or relation may bring into its module, whether or not the
  module reads that column: a field of the shape or source, an output of the
  table or query, or an output of a relation `let` that it, or a relation that
  it reads, collects. That is PIE-S2391 at the constant or its import item. The
  other names of the exporting module stay free: a field that a query reads and
  does not select, and what the module does not export.
- An import or export item that names no constant or names it under another kind
  gets the errors of every other kind (PIE-S2704, PIE-S2705). A constant without
  a valid value has its own error only: the reads of it, in its module and in
  others, add none.
- `constant` is a word of the language only as the kind of an import or export
  item, where a name cannot stand; it stays a free name everywhere else, also
  for a constant (`export constant constant`).

`check`, `emit-sql` (one declaration or `--all`), `explain` (`--lineage` too),
`capabilities`, `export-dbt` and `export-cube` take `--set NAME=VALUE` with
`--project`, and [`compile_sql`, `compile_all_sql`](spec/python-compile-api-v1.md)
and [`compile_query`](execution.md) take the same values as
`constants={"NAME": "VALUE"}`. NAME is the name that the constant is declared
with, never an import's alias, and every module that reads the constant gets
the value. One module of the project must declare it: a name that several
modules declare is a usage error that names them, and a constant of a
dependency package cannot be set, because the package's own pin holds its
value. The SQL is byte-identical to the SQL of the source with that value.
Where a value was set, the compile records say so: the module's entry in the
`sources` of an [SQL emission document](spec/project-cli-json-v2.md#emit-sql-result),
and in the modules of a query bundle, lists each constant's `name` and `value`.
Without a set value a record is what it was.

Project SQL writes a `Bool`, `Int`, `Float` or `Text` read exactly as it
writes that literal, a bound value under `--literal-policy bind-safe`
included. A `Date` or `Timestamp` read is a typed literal,
`CAST('2024-01-31' AS pg_catalog.date)` and
`CAST('2024-01-31 08:30:00.250000' AS pg_catalog.timestamp)` for PostgreSQL,
`CAST('2024-01-31' AS DATE)` and `CAST('...' AS DATETIME(6))` for MySQL,
`CAST('2024-01-31' AS DATE)` and `CAST('...' AS TIMESTAMP)` for DuckDB and
text for SQLite, whose dates are text. It stays a literal under `bind-safe`,
and it stands wherever a field or a
[header parameter](#query-header-parameters-in-explicit-module-projects) of
its type may stand beside the operation: what an operation refuses for
`Date` operands on a target, such as `quarter`, stays refused.
The argument of an aggregate or window function is another matter, in a single
file too: it takes a field, or a literal or constant of `Bool`, `Text`, `Int`
or `Float` where the function admits one, and refuses a `Date` or `Timestamp`
constant, as in `max(cutoff)` and `lag(cutoff, 1)` (PIE-S2104 or PIE-S2315).
`execute()` runs a query that selects a `Date` constant as an output. It
refuses one that selects a `Timestamp` constant or a value computed from such
constants alone, such as `date_trunc("minute", since)`, as it refuses a
PostgreSQL `Timestamp` parameter there (PIE-R1004 `QUERY_NOT_EXECUTABLE`,
detail `parameter_output_not_admitted`).

A long `Text` constant costs its length once in `check`, however often it is
read. The SQL holds its text at each read, so a statement whose `Text` literals
alone pass the `sql_bytes` limit, 8 MiB, is refused before it is built
(PIE-B1007 `sql_byte_limit_exceeded`; with bound values,
`artifact_byte_limit_exceeded`), as its only blocker. The arguments of a window
function count too, such as the default of a `lag` or `lead`. The literals of
outputs that nothing reads count only where the SQL holds them: DuckDB's SQL
drops such outputs, so they do not count there.

A constant is one value for the whole project, chosen when the SQL is
compiled. A value that changes from one execution to the next is a query
header parameter, which the database gets beside the SQL.

### Feature support by target

[Capabilities by mode and target](capabilities.md) shows, for each feature
family, what single files and projects accept and emit on each target.
The table below compares PostgreSQL and MySQL. "Project" means
`emit-sql --project` with explicit modules. For the other targets see
[SQLite files](#sqlite-single-files), [SQLite projects](#sqlite-projects)
and [DuckDB projects](spec/duckdb-arrow-route-v1.md#admission).

| Feature | PostgreSQL single file | MySQL single file | PostgreSQL project | MySQL project |
| --- | --- | --- | --- | --- |
| `concat(a, b)` ([Expressions](#expressions)) | `(a \|\| b)` | `CONCAT(a, b)` | emitted; refused for only `None` (PIE-B1003) or a binding-width `Text` (PIE-B1004) | emitted for a common text profile and a known result width up to 16,777,216 characters |
| `same_value(a, b)` ([Expressions](#expressions)) | `(a IS NOT DISTINCT FROM b)` | `(a <=> b)` | select items, WHERE, `let` and `qualify`, also after a JOIN; and a JOIN `on`, where a comparison of the two inputs is written with `=` ([Expressions](#expressions)); `Float` where `==` is | as PostgreSQL, always `<=>`; two `Float` operands may be [compared as sums with zero](#mysql-float-equality) |
| `stddev(x)` ([Aggregates](#aggregates-and-grouping)) | `Int` and `Float` | `Float` (`STDDEV_SAMP`); `Int` refused (PIE-B1000) | `Int` and `Float` | refused: `Int` PIE-B1003, `Float` PIE-B1004, except `STDDEV_SAMP` as the only select item of a global aggregate over one direct nullable `Float` field of one source with no `let`, other clause or header parameter |
| `variance(x)`, `pvariance(x)`, `pstdev(x)` ([Aggregates](#aggregates-and-grouping)) | `Int` and `Float` (`VAR_SAMP`, `VAR_POP`, `SQRT` of `VAR_POP`) | `Float` (`VAR_SAMP`, `VAR_POP`, `STDDEV_POP`); `Int` refused (PIE-B1000) | `Int` and `Float` | refused: `Int` PIE-B1003, `Float` PIE-B1004, except `VAR_SAMP`, `VAR_POP`, `STDDEV_POP` in the shape of `stddev` |
| `median(x)`, `quantile(x, q)` ([Aggregates](#aggregates-and-grouping)) | `Int` and `Float` (`PERCENTILE_CONT ... WITHIN GROUP`) | refused (PIE-B1000) | `Int`; `Float` refused (PIE-B1004) | refused (PIE-B1003) |
| `first(x, order by k, id)`, `last(...)` ([Aggregates](#aggregates-and-grouping)) | `(ARRAY_AGG(x ORDER BY k ASC, id ASC))[1]`; `last` flips every direction | refused (PIE-B1000) | as a file; the value keeps its carrier; a key orders as a relation ORDER BY key (R19), else PIE-B1003 `first_last_order_key_not_admitted` | `MAX(CASE WHEN <rank> = 1 THEN x END)` over a `ROW_NUMBER()` derived table, only in the qualified forms that [Aggregates](#aggregates-and-grouping) lists; otherwise refused (PIE-B1003 `first_last_not_admitted`) |
| `sum(1 for o in group if t)`, `sum(o.f for o in group if t)` ([Aggregates](#aggregates-and-grouping)) | `COUNT(CASE WHEN t THEN 1 END)`; `COALESCE(CAST(SUM(CASE WHEN t THEN CAST(f AS pg_catalog.int8) END) AS pg_catalog.int8), 0)` | count `COUNT(CASE WHEN t THEN 1 END)`; sum refused (PIE-B1000) | as PostgreSQL single file, `schema_version = 2` (PIE-S2334 in a `schema_version = 1` project); no JOIN inputs | the same count for a field-reading Boolean test. The sum needs the [checked MySQL sum forms](#aggregates-and-grouping) or is PIE-B1004 |
| `any(t for o in group)`, `all(t for o in group)` ([Aggregates](#aggregates-and-grouping)) | `(COUNT(CASE WHEN t THEN 1 END) > 0)`; `(COUNT(CASE WHEN t THEN NULL ELSE 1 END) = 0)` | as PostgreSQL, an integer 0/1 | as PostgreSQL single file, `schema_version = 2` (PIE-S2334 in a `schema_version = 1` project); no JOIN inputs | as single-file MySQL for a Boolean test that reads a field |
| `max(a, b)`, `min(a, b)` ([Expressions](#expressions)) | `CASE WHEN` of `<`/`>` and `IS NOT NULL`; `Int`, `Decimal`, `Float`, `Text`, `Date`, `Timestamp`, `UUID`, `Bool` | as PostgreSQL; a `Bool` result arrives as an integer 0, 1 or NULL, as every computed `Bool` does on MySQL | `Int`, `Decimal`, `Float`, `Text`, `Date`, `Timestamp`, `UUID` as their comparison and conditional are; `Bool` refused (PIE-B1003) | as PostgreSQL project |
| `lpad(s, width, fill)` ([Expressions](#expressions)) | `CASE WHEN length(s) >= width THEN s ELSE lpad(...) END`; a literal width outside the signed 32-bit range refused (PIE-S2385 at check) | `CASE WHEN CHAR_LENGTH(s) >= width THEN s ELSE LPAD(...) END`; a result past the server's packet fails | emitted for a width with a proven bound; one that can leave the signed 32-bit range, or a computed one beside a header parameter, has a guard, and a result above 268,435,454 characters fails with `lpad_result_limit_exceeded`; refused for a width with no value in that range (PIE-B1002) and for one without a bound (PIE-B1004) | emitted for a width proven in the signed 32-bit range; a result past the server's packet fails with `lpad_result_limit_exceeded`; refused for another width (PIE-B1002) and for one without a bound (PIE-B1004) |
| `add_months(d, n)` ([Expressions](#expressions)) | `d + make_interval(years => 8000, months => n)` in a guard, less 8000 years | `DATE_ADD(d, INTERVAL n MONTH)`, `d` in a guard | emitted; a `None` argument refused (PIE-B1003) | as single-file MySQL for a Date and an integer month offset |
| `quarter`, `weekday`, `day_of_year`, `iso_year`, `iso_week`, `second`, `microsecond`, `months_between`, `add_months` of a `Timestamp`, `date_trunc` units `quarter`, `week` and `second` ([Expressions](#expressions)) | refused (PIE-B1000) | refused (PIE-B1000) | refused (PIE-B1003 `call_signature_not_admitted`; a unit `date_trunc_unit_not_admitted`; an ORDER BY key `order_expression_not_admitted`) | as PostgreSQL project |
| `now()` ([Expressions](#expressions)) | `(statement_timestamp() AT TIME ZONE 'UTC')`, in SELECT items and WHERE | `UTC_TIMESTAMP(6)`, in SELECT items and WHERE | emitted, compiled and bound as a template | `UTC_TIMESTAMP(6)` in SELECT items and WHERE, including `date_of(now())` |
| Always-null numbers, D-12 ([Expressions](#expressions)) | typed NULL casts | typed NULL casts | `Int` arithmetic with `None`; `Float` and `Decimal` refused | as PostgreSQL |
| `Float` equality ([Float values](#float-values)) | comparisons, GROUP BY and direct-column DISTINCT on one source, set forms in projects only | comparisons, GROUP BY, direct-column DISTINCT on one source and window keys, with [MySQL's `Float` keys](#mysql-float-keys) | comparisons, GROUP BY, DISTINCT, ORDER BY, every set form, window `partition by` and `order by`, `string_agg` order keys and FULL JOIN equalities, also over a window `percent_rank` or `cume_dist` result | comparisons, `same_value`, `in` and `not in`, `nullif`, relation ORDER BY, FULL JOIN equalities, GROUP BY, DISTINCT, window `partition by` and `order by` and every set form, also over a window `percent_rank` or `cume_dist` result (its relation ORDER BY excepted), with [MySQL's `Float` keys](#mysql-float-keys), but no key, and no set but `union all`, over a value that comes from a `stddev`, `variance`, `pvariance` or `pstdev` result (PIE-B1003) |
| JOIN aggregates without fan-out ([Aggregates](#aggregates-and-grouping)) | accepted | accepted | accepted | accepted; `sum(Int)` stays PIE-B1004 outside the guarded `SUM` of the [MySQL project sum(Int) forms](#mysql-project-sumint-forms), the S03 JOIN and two-level forms and MC's JOIN families among them |
| Top-level constants and `--set` ([Top-level constants](#top-level-constants)) | literals; `DATE '...'`, `TIMESTAMP '...'` | as PostgreSQL; a `Timestamp` always with six fractional digits, a `DATETIME(6)` | literals; `CAST('...' AS pg_catalog.date)`, `CAST('...' AS pg_catalog.timestamp)` ([Constants in projects](#constants-in-projects)) | literals; `CAST('...' AS DATE)`, `CAST('...' AS DATETIME(6))` |
| Project aggregate arguments ([Aggregates](#aggregates-and-grouping)): `count`/`count_distinct` of `Text`, `Bool`, `Float`, `Decimal`; `min`/`max` of `Float`, `Decimal`; `sum`/`avg` of `Float`; a row expression argument (`sum(qty * 2)`) | emitted (unchanged) | emitted (unchanged) | emitted, also an argument holding a scalar call over JOIN rows (`count(lower(r.label))`); direct `sum(Decimal(p, s))` emits as checked `numeric(p + 19, s)` only for `p + 19 <= 65`; Decimal `avg` and other Decimal sum shapes stay PIE-B1004 | as PostgreSQL for a single finite DOUBLE in `count_distinct` and for signed integer arithmetic such as `sum(qty * 2)`. Float `sum` and `avg` of a column are [Float totals](#float-totals). Decimal `sum` requires a single whole-source sum, a non-null unique `Int` key and `p <= 43`. A direct `sum(Int)` needs a [guarded form](#mysql-project-sumint-forms) |
| `count_distinct(a, b, ...)` ([Aggregates](#aggregates-and-grouping)) | `COUNT(DISTINCT CASE WHEN a IS NOT NULL AND b IS NOT NULL THEN ROW(a, b) END)` | `COUNT(DISTINCT a, b)` | as PostgreSQL single file, `schema_version = 2` (PIE-S2334 in a `schema_version = 1` project), also over JOIN rows | `COUNT(DISTINCT a, b)` on direct signed `Int`, `Bool` and binary-collated NO PAD `Text` fields |
| `len(c.xs)`, `sum(o.f for o in c.xs ...)`, `any(t for o in c.xs)` ([Nested relations](#nested-relations-collect-and-unnest)) | `sum` and `any` refused at check (PIE-S2334; a single file collects no list); `len(c.xs)` has no list to read (PIE-S2102 for an unknown field, or only the Collect's own refusals) | as PostgreSQL | the count column; `sum` and `any` a scalar subquery over `pg_catalog.unnest` of the list's arrays | refused (PIE-B1003 `collect_not_admitted`) |
| `min(x)`, `max(x)` of a `Timestamp` or `Date` ([Aggregates](#aggregates-and-grouping)) | emitted (unchanged) | emitted (unchanged) | emitted (unchanged) | `MIN(x)` and `MAX(x)` keep `DATETIME(6)` or `DATE` in groups and windows. An empty input or frame gives NULL |
| `asof left join`, `asof inner join` ([Backward asof JOIN](#backward-asof-join)) | emitted | emitted, except in a relation with a FULL JOIN (PIE-B1000) outside seven qualified files ([0.1.12](release-notes-archive.md#an-asof-join-beside-a-full-join-in-seven-mysql-single-files)) | emitted in a table or query without a relation `let NAME:` block whose FROM is not a table function, elsewhere refused (PIE-S2336); a `let NAME:` block as the joined input is PIE-S2386 in a project; an aggregate after it only where its `on` keys match a unique key (PIE-S2333) | as PostgreSQL |

### SQLite single files

`pietto emit-sql FILE --dialect sqlite` writes SQLite SQL for one file, as
text or as [CLI JSON v1](spec/cli-json-v1.md) with `"dialect": "sqlite"`. It
covers a flat subset: a table or query that reads one `sqlite.table` source
or a JOIN of such sources directly, with `where`, `select`, `order by`,
`limit`, `group by`, `having` and the aggregates `count`, `count_distinct`,
`min`, `max`, `sum` and `avg`, over
`Int`, `Text`, `Bool` and `Float` fields. A `Bytes` field can be selected
directly, tested for NULL or compared to another `Bytes` field with
`==`, `!=` or `same_value`. It cannot supply a grouping, DISTINCT or ordering key.
The other expressions are fields, literals, a comparison (`==`, `!=`, `<`, `<=`, `>`, `>=`) of two
values of one type, inclusive ranges, `in` and `not in` lists of the same
type, `and`, `or`, `not`, `is None` and `is not None`. A NULL list item
preserves SQL's three-valued logic. An empty list matches no value.
Arithmetic is `+`, `-` and `*` of two `Int` values, `+`, `-`, `*` and `/`
where at least one of the two is a `Float`, unary `-` and `abs`. Write
`Float(a) / b` for the quotient of two `Int` values.
Use `x if flag else y`, `coalesce`, `nullif` and `same_value` on values
of a single type. A missing flag chooses `y`. `concat`, `trim`, `contains`
and `starts_with` accept text fields. A search treats `%` and `_` as
ordinary characters. SQLite can store an embedded NUL, which truncates
`length` and `substr` and can change what `replace` matches. A single file
therefore needs a literal text input to `len` or `substr`, and a literal
search string in `replace`. The file's string literals exclude NUL.
`ends_with` tests a literal suffix against all bytes, even after NUL.
SQLite `lower` and `upper` change ASCII letters only. For example,
`lower("ÉCOLE")` returns `"École"` and `upper("école")` returns `"éCOLE"`.
For a comparison that must ignore accents or Unicode case, use a column
normalized under the rules you need.
A filtered count or sum, group `any` and `all`, and ordered `string_agg`
follow the [SQLite aggregate rules](spec/sqlite-project-v1.md#aggregate-inputs-and-integer-sums).
`select distinct` accepts direct fields, with only visible ORDER keys.
`count_distinct` takes any of these four field types, and `sum`, `avg`,
`min` and `max` an `Int` or `Float` field or `+`, `-` and `*` of such fields
and literals, but after a JOIN `min` and `max` take a field only (PIE-S2315 at
`check`). `check` refuses all four of a `Text` or `Bool` field on every target
([Aggregates](#aggregates-and-grouping)). A GROUP BY or ORDER BY key is a
field, and in a relation with an aggregate an ORDER BY key is a selected
GROUP BY key or aggregate. A `having` condition reads selected GROUP BY keys
and aggregates by their output names, as `check` requires; the SQL writes
each key and aggregate itself, never its output name. The SQL writes a
`Bool` literal as `1` or `0`, never as `TRUE` or `FALSE`, which SQLite reads
as a column of that name, in any letter case, when the table has one, and in
WHERE and HAVING also as an output so named. Use `sign(n)`, `Text(n)` and
`Float(n)` with an `Int` operand.
`sqlite.table("users")` names one bare table; a string with a dot, which
would name a schema or an attached database, fails `check` with PIE-S2306 at
the string (see [Sources and relations](#sources-and-relations)). The SQL
quotes every name in backticks and writes every field with its table name,
as in `` `users`.`id` ``, so that a column the table lacks fails the
statement: SQLite would read a double-quoted name that names no column as
text, and a bare name in WHERE, GROUP BY or ORDER BY can name an output.

An INNER, LEFT, RIGHT, FULL or CROSS JOIN follows the rules of
[single-file JOINs](#single-file-joins). An `on` holds the expressions of a
`where`, and each input is a `sqlite.table` source, which may be read more
than once. A FULL JOIN takes only equalities (`==` or `same_value`) of `Int`
fields, as on the other targets:

```pietto
shape Item:
    order_id: Int
    qty: Int
    price: Float

shape Order:
    id: Int
    region: Text
    order_key = unique(id)

source items: Item = sqlite.table("items")

source orders: Order = sqlite.table("orders")

query sales:
    from items
    let o = orders
    inner join o on o.id == items.order_id
    group by o.region
    select:
        region = o.region
        units = sum(items.qty)
        revenue = sum(items.qty * items.price)
```

After a JOIN the SQL names each input by its binding,
``FROM `items` AS `items` INNER JOIN `orders` AS `o` ON ...``, and
writes every field with that name. SQLite takes `o` and `O` for one name, so
the second of two such bindings is written `O_2`. SQLite joins at most 64
tables, and more are refused.

Every other form fails `emit-sql` with PIE-B1000, `SQLite SQL emission is not
implemented for RelationIR: <name>. <reason>`, in the existing backend order:
among them `/` of two `Int` values, `%`, a comparison of an `Int` with a
`Float`, arithmetic over an aggregate, every aggregate not named above, a
table or query that reads another, alone or in a JOIN, an asof JOIN, a
relation `any(...)`, `Decimal`, `Date`,
`Timestamp`, `UUID` and nested values, windows, other function
calls, and every table and query of a file that
declares a top-level constant, which `--set` needs. A project's SQLite SQL
has rules of its own ([SQLite projects](#sqlite-projects)). For a single file
Pietto writes the SQL text only; it runs no SQLite statement and opens no
database file.

The SQL assumes, and does not check, these properties of the database it
runs on:

- Every table a source names is a `STRICT` table whose column is `INTEGER`
  for an `Int` field, `REAL` for a `Float`, `TEXT` for a `Text` and `BLOB`
  for `Bytes`. SQLite has
  no Boolean column type, so a `Bool` column is an `INTEGER` that holds only
  0, 1 or NULL: a 2 would pass `where flag` and fail `where flag == True`.
- Every `TEXT` column has the default `BINARY` collation and the database
  encoding is UTF-8; a `COLLATE NOCASE` column would make `"a"` and `"A"` one
  value.
- Every `REAL` value is finite. SQLite stores a NaN as NULL but keeps an
  infinity, which is not a Pietto value.

Under these premises the SQL means what the rules of this page say, with
these SQLite facts:

- **Int.** The whole signed 64-bit range is kept, compares and is a `min` or
  `max` exactly, both extremes included. SQLite itself turns an operation
  that leaves signed 64 bits into a `REAL` value. The SQL tests each result,
  so such a statement fails with SQLite's `integer overflow`, as PostgreSQL's
  fails: `qty + 1` is
  ``CASE TYPEOF(`t`.`qty` + 1) WHEN 'real' THEN ABS(-9223372036854775807 - 1) ELSE `t`.`qty` + 1 END``.
- **Text.** Values compare, order and group by their UTF-8 bytes, which is
  Unicode code point order: `"A" < "Z" < "a"`, `"a"` and `"A"` are different
  values, and so are a precomposed `"é"` and an `"e"` followed by a combining
  accent. A PostgreSQL or MySQL collation may order the same values otherwise.
- **Bool.** SQLite has no Boolean value: a comparison is the integer 1 or 0,
  as a `Bool` literal is written, so a `Bool` result arrives as an integer
  0, 1 or NULL, as on MySQL.
- **Float.** A `STRICT` `REAL` column does not keep the sign of a zero:
  SQLite stores `-0.0` as `0.0`. Unary minus uses `-1.0 * x` and
  `abs(x)` uses `ABS(x) + 0.0` to preserve the [Float rules](#float-values)
  even at zero. SQLite's own `-x` can lose the negative zero, and its
  `ABS` retains a negative zero. `+`, `-`, `*`, `/`, `sum` and `avg` carry the
  [checks of project SQL](spec/sqlite-project-v1.md#checked-float-results).
  SQLite itself returns an infinity past the finite range, `0.0` for an
  underflow and NULL for a zero divisor. The statement fails there instead,
  with `bad JSON path: 'Pietto Float overflow'`, `'Pietto Float underflow'` or
  `'Pietto Float division by zero'`. An `Int` operand beside a `Float` is
  converted to binary64.
- **Checks.** `x if test else y` runs the branch that it takes, `and` and `or`
  do not run a right side when the left one decides the result, and a range
  `lo <= v <= hi` does not run `hi` when `v` is below `lo`. So
  `1.0 / x if x != 0.0 else None` never fails with a zero divisor, and neither
  does `x != 0.0 and 1.0 / x > 0.5` or `0.5 <= x <= 1.0 / x` as a value. The
  items of an `in` list and the operands of a comparison may all run. The parts
  that `and` joins at the top of a `where` or an `on` have no fixed order, as in
  PostgreSQL, and a range there is two parts. Put the guard inside one part:
  `where (1.0 / x > 0.5 if x != 0.0 else False)`.
  Each database also decides which rows it computes. A statement with a
  `limit` that drops the failing row, for example, can fail on PostgreSQL and
  give rows on SQLite, or the other way round.
- **Depth.** Each check repeats its operands. SQLite reads at most 1,000
  levels in one expression, and a checked operation takes three, so a chain of
  more than about 320 operations is refused. SQLite moves each `on`, and the
  tests of a `having` that read only keys, to the `where`, so these share its
  levels: each takes one more there. SQLite's parser also has 2,500 places for
  the parts of a statement that are open at one point. Tests of a checked
  operation that are nested on the right of one another reach that first, so
  about 350 `b and (...)`, or 120 `1 + (1 if n <= m <= (...) else 0)`, are the
  most. A single file reports PIE-B1000.
- **Order.** The language leaves the place of NULL in an order to the target,
  and SQLite's own default puts NULL first in ascending order. SQLite SQL
  writes `NULLS LAST` after every ascending key and `NULLS FIRST` after every
  descending one, so NULL sorts last ascending and first descending: the
  default that PostgreSQL documents, which the PostgreSQL emitter's SQL keeps
  by writing no NULLS clause. Tied rows have no promised relative order, and
  `limit 0` keeps no rows.
- **Aggregates.** `count` gives an integer, 0 over no rows, and
  `count_distinct` the number of distinct non-NULL values as the rules of
  `Text` above compare them, 0 over no rows. `min` and `max` keep their
  argument's type and give NULL over no rows or over only NULL values. A
  `group by` over no rows gives no rows, and NULL keys form one group.
- **Sum.** SQLite's own `sum` of integers fails as soon as a partial sum
  leaves signed 64 bits, even where the total fits. The SQL adds the high and
  the low 32 bits of the values apart, so the `sum` of an `Int` is exact in
  any row order and fails with `integer overflow` only where the total itself
  leaves signed 64 bits, as on PostgreSQL. This holds for up to 2^31 - 1 rows
  in a group. Past that the statement may fail, but never gives a wrong
  total. A `Float` `sum` uses SQLite's compensated summation. It fails where
  its running total leaves the finite range, which the order of the rows can
  decide, as on PostgreSQL.
- **Average.** `avg` of an `Int` is written `AVG(CAST(x AS REAL))`, so the
  values are cast to binary64 before they are averaged, as on PostgreSQL and
  MySQL; it gives a `Float`, NULL over no rows or over only NULL values.
  SQLite sums the values with compensated summation, so the result may differ
  from PostgreSQL's and MySQL's average of the same values in its last bits,
  or by more when large values cancel: SQLite gives 1/3 for 1, 2^53 and
  -2^53, where summation from left to right gives 0. The language leaves the
  summation of a binary64 average to the target. `avg` of a `Float` is the
  checked `AVG(x)`; PostgreSQL and MySQL divide the sum by the count
  ([Float totals](#float-totals)).

These rules hold on one measured SQLite library, which its version, source id
and compile options identify together. A version number alone is not that
identity, and no other build is qualified; the SQL text is the same whatever
library later runs it.

### SQLite projects

`pietto emit-sql --project ... --dialect sqlite`, with or without `--all`,
and `compile_sql` and `compile_all_sql` with `dialect="sqlite"` write SQLite
SQL for a table or query of an explicit-module project. Use one or more
`sqlite.table` sources, or a typed [VALUES relation](spec/sqlite-project-v1.md#literal-relations-and-projected-inputs)
([SQLite project mode](spec/sqlite-project-v1.md)).
The forms are those of single files, `where`, `select`, `group by`,
`having`, `order by`, `limit`, `count`, `count_distinct`, `min`, `max` and
`avg` over `Int`, `Text`, `Bool` and `Float` fields, with query header
parameters of those four types too, read in `select`, `where` and `having`.
Project fields and parameters can also use [civil dates and timestamps](spec/sqlite-project-v1.md#civil-dates-and-timestamps).
Compare like types, also with a `Text` literal that spells one value, order,
group, partition and join by a field, take its `min`, `max`, `count`,
`first` or `last`, or extract calendar components. The SQL writes such a literal in the stored
values' width, so `ts >= "2024-01-31 08:30:00"` compares with
`'2024-01-31 08:30:00.000000'`.
`date_of(occurred_at)` keeps the stored day, even in the last microsecond.
Read `UUID` fields and parameters, test them for NULL or use `==` and
`!=` between UUIDs. Each stored UUID takes exactly 16 bytes in network order.
A `Bytes` field reads a `BLOB` column. It supports direct reads, NULL tests
and `==` or `!=` between two such fields. A project cannot use `Bytes` as
a parameter, an aggregate or window input, or a JOIN, group, order or
DISTINCT key. Direct fields of the four original types from a supported
JOIN can also appear in `select distinct`.
The project route checks that text has no NUL. It can use `len`, `substr`
and `replace` on text fields, with the usual literal indices of `substr`.
It also accepts [text suffixes, bounded padding and literal patterns](spec/sqlite-project-v1.md#text-patterns-and-padding).
Each JOIN comparison connects a new input to an earlier one using two
fields of the same type, written out or as a relationship call, whose
body the SQL writes. Combine comparisons with `and` or `or`.
`any(...)` and `not any(...)` over a `sqlite.table` source, in `where` or
in the `select` of a relation without grouping, also nested, over JOINs and
in a relation that reads one source through tables and queries that only
rename and filter, are `EXISTS` and `NOT EXISTS`
([existence tests](spec/sqlite-project-v1.md#existence-tests)).
An `any(...)` over a table or query, in a `let`, in a `where` before a later
JOIN or in a table or query that the selected relation reads is BLOCKED.
A project also has `sum` of an `Int` field whose contract `int_range` lies on
one side of zero, with a `min` of 0 or more or a `max` of 0 or less, written
`SUM(x)`. SQLite fails a sum as soon as a partial sum leaves signed 64 bits,
whatever the result: over values of both signs it may fail where the exact
sum fits, and whether it fails depends on the order it reads the rows in,
which an index can change. Over values of one sign every partial sum lies
between zero and the result, so the statement fails with SQLite's
`integer overflow` exactly where PostgreSQL's exact sum raises SQLSTATE
22003. A mixed-sign range needs a proof from a grouping or partition key,
a required filter or a unique key that bounds all partial sums
([integer sums](spec/sqlite-project-v1.md#aggregate-inputs-and-integer-sums)).
Without one, emission is BLOCKED with PIE-B1004 `sum_range_proof_missing`. The `int_range` of an
`avg`'s field is the range evidence of [Aggregates](#aggregates-and-grouping).
`Int` arithmetic, `+`, `-`, `*`, unary `-` and `abs(x)` over `Int` fields and
literals, may appear in `select` and `where`, and `+`, `-`, `*` and unary `-`
also as the argument of `count`, `min`, `max`, `avg` and `sum` (`check` refuses `abs` there,
PIE-S2315), when its range is proved. Each field read contributes its
contract `int_range`, each read on its own, and each literal its value; the
bounds of each operation are computed from those of its operands, and those
of every result, intermediate ones and an aggregate's argument row by row
included, must lie inside signed 64 bits, since SQLite turns an `Int` result
outside them into a `REAL` without an error. So `x + 1` needs an
`int_range` whose `max` is below 9223372036854775807, and `abs(x)` one whose
`min` is above -9223372036854775808; otherwise the statement is BLOCKED with
PIE-B1004 `int_arithmetic_range_proof_missing`. When both operands
are the same field, `x - x` is zero for non-null `x`, and `x * x` cannot
be negative. The square must still fit. Integer `/` and `%` require a divisor proved nonzero and safe operands.
`Int` arithmetic on parameters stays
refused, and so does arithmetic that reads an aggregate, which passes
`check`; `check` refuses arithmetic in `having` (PIE-S2327) and arithmetic
over `group by` keys in the `select` of an aggregated relation that selects
no aggregate (PIE-S2319); beside an aggregate, such arithmetic is BLOCKED
with PIE-B1003 `expression_not_admitted` and
`select_expression_not_admitted`.
On `Float` a project has `+`, `-`, `*` and `/` of two `Float` values in
`select` and `where`, parameters included, and `sum` and `avg` of a field or
of `+`, `-` and `*` of `Float` fields and `Float` literals. As a window, both
take a field and the whole partition or a frame from `unbounded preceding` to
`current row`. The SQL checks each result, so a value past the finite range, an
underflow or a zero divisor fails the statement, as on PostgreSQL ([checked `Float`
results](spec/sqlite-project-v1.md#checked-float-results)). An operation of an
`Int` and a `Float` needs `Float(n)`, which an aggregate argument does not
take. Guard a divisor with `x if test else y`: the parts of a `where` have no
fixed order. A `Float` `%` and the `median` and `quantile` of a `Float` stay
refused, and so do `stddev` and `variance`.
A project can also calculate ranking, value and aggregate windows over
a source or a supported join, with `Date` and `Timestamp` fields among
the partition and order keys. The compiler checks ordering and partition
keys and bounds every intermediate sum, including when a moving frame
drops a row. For an example of the order requirement, `first(x, order by id)`
can return NULL even if a later value is present. Its ordering keys together
with the grouping keys must cover a verified non-null unique key.
See the [aggregate and window rules](spec/sqlite-project-v1.md#aggregate-inputs-and-integer-sums)
for compound distinct counts, integer percentiles and supported frames.
A table or query may also join `sqlite.table` sources, including a self-join.
Bind the new source with `let x = source`. An `inner`, `left`, `right` or
`full join x on ...` compares a field of `x` with one of an earlier input
of the same type, including `Float`, `Date` and `Timestamp`. Use `a == b` to leave NULLs unmatched
or `same_value(a, b)` to match two NULLs. Combine matches with `and`.
A `cross join x` has no `on` and returns every pair. A LEFT JOIN preserves
the earlier inputs, a RIGHT JOIN the new source, and a FULL JOIN both.
Missing rows supply NULLs. An aggregate
over rows a JOIN may repeat still fails with PIE-S2333. An asof JOIN,
a JOIN to a table, query or relation `let`, a relationship match or any
other `on` is BLOCKED with PIE-B1003 `join_condition_not_admitted`. A query
that reads a JOIN query which only filters and selects fields, as the
PIE-S2334 remedy for a group generator over JOIN rows suggests, is one
SELECT over the JOIN; a read of a query that groups, deduplicates, orders,
limits or computes a column is BLOCKED with PIE-B1003
`query_shape_not_admitted`.
The emission contract gives the table as the `relation` `{"namespace":
"main", "name": NAME}`, where NAME is the `sqlite.table` string exactly,
and each field's storage ([emission contract values](project-package.md#emission-contract-values));
every other form, and a contract that does not fit, is BLOCKED with the
details of the specification's
[compile refusals](spec/sqlite-project-v1.md#compile-refusals).

The SQL is one `SELECT` over `` `main`.`<table>` AS `s0` ``, each JOIN adding
`` <kind> JOIN `main`.`<table>` AS `s1` `` and its match if present, with `s2`,
`s3`, ... for later inputs, and each `any(...)` an
`` EXISTS (SELECT 1 FROM `main`.`<table>` AS `sN` WHERE ...) `` with the next
alias. It writes every field as `` `sN`.`<column>` ``
with its input's alias, quotes every name in backticks, writes each
parameter read as `?N`, numbered from 1 by its first read, writes a `Bool`
literal as `1` or `0`, and ends every ascending key with `NULLS LAST` and
every descending key with `NULLS FIRST`, as single files do. It writes
`abs(x)` as `ABS(x)` and a unary `-` before an `Int` literal as one signed
literal, so `-9223372036854775808` is SQLite's `INTEGER` minimum. It keeps
the single-file premises above except the collation: project SQL writes
`COLLATE BINARY` at each `Text`, `Date` and `Timestamp` comparison, a JOIN's
`on` included, `group by` key, `order by` key, window key, `count_distinct`
argument and `min` or `max` argument, so a
`COLLATE NOCASE` column still compares by its bytes, and the contract's
`Text` collation `BINARY` names that comparison, not the column's. It writes
each window inline as `OVER (...)`, with the frame the plan resolves written
out. `compile_query(dialect="sqlite")` compiles
such a query for the read-only
[`sqlite_file` route](execution.md#sqlite-file-route).

## Types and shapes

The builtin scalar names are:

```text
Any Bool Bytes Date Decimal Float Int Json Text Timestamp UUID
```

Enum declarations are nominal definitions rather than builtin scalar names.
A declared type has two nullability states: a bare type such as `Int` is
never None, and `Int | None` may be None. This holds alike for shape fields,
`constraint`, `derive` and `def` parameters and results, query header
parameters and typed VALUES columns. A type alias names a type that is never
None, so `type Email = Text | None` is PIE-P1000: write `type Email = Text`
and declare `email: Email | None` where the value may be None. The retired
spellings `T not null` and `T nullable` are PIE-P1000 too, with a suggestion
to write `T` or `T | None`. A field of a source without a shape keeps unknown
nullability. These nullability rules, Nullability v1, freeze with `0.2.3`; a
Nullability v2 waits for the next breaking release, which has no version
until the owner names one (PL.143 (6), PL.158 (3)).

```pietto
type Age = Int:
    ensure 0 <= self <= 130

enum Status:
    active
    suspended

enum Priority: low, high

shape User:
    id: UUID
    age: Age | None
    status: Status
    email: Text | None
```

Shape items may include fields and named calls such as `valid = check(id > 0)`,
`key = unique(id)` and `lookup = index(id) when id > 0`. An admitted unique
declaration is a trusted Pietto model contract whose authored NULL policy
defaults to `NULLS_DISTINCT`. On an exact source row output, all-`NON_NULL` determinants provide strict row uniqueness;
otherwise the evidence remains lax and usable under standard equality.
This does not claim catalog enforcement, DDL, or physical database UNIQUE
behavior. The data is checked against declared keys only by an execution
attempt of a statement that joins sources and aggregates: always on
`sqlite_file` and `duckdb_arrow`, and on `postgres_rows`, `postgres_adbc` and
`mysql_rows` with the premise's `verify_keys=True`
([Declared-key verification](execution.md#declared-key-verification)). The
first two also check the keys of a single source under an aggregate with its
own `order by`, such as `first`; only the last three count an aggregate window
over the joined rows as an aggregate here. A
`unique(...)` key over a `Float` field means that
no two rows are `==` equal, so a source holding both `-0.0` and `0.0` in that
key violates it.

Constraints and derivations return one explicit expression:

```pietto
constraint Positive(value: Int) -> Bool:
    return value > 0

derive Increment(value: Int) -> Int:
    return value + 1
```

As with `def`, the `return` line may instead follow the header's ':', as in
`constraint Positive(value: Int) -> Bool: return value > 0`.

This source spelling does not turn constraints or derivations into general
runtime-callable functions; their existing semantic roles remain unchanged.

### Text values

A `Text` is a sequence of characters, and the spaces at its end count:
`"ab" == "ab "` is False. A project's emission contract names the type of each
column ([`Text` storages](project-package.md#text-storages)). There the value of
a PostgreSQL or MySQL `CHAR(n)` column is its text without the spaces at the
end, whatever the server pads it with: a stored `ab` equals `"ab"`, and no such
column equals `"ab "`.

### Float values

A `Float` is a finite IEEE-754 binary64 value. NaN and ±Infinity are not
Pietto values: no spelling makes one, and a project source contract's
`finite_float` domain excludes them. `-0.0` and `0.0` are two encodings of one
value.

- **Equality.** `a == b` is Python's float equality: `-0.0 == 0.0`, and every
  other pair is equal exactly when its bits are. `!=` is its negation. The
  same law serves comparisons, `in`, `nullif`, `any`/`exists` predicates,
  JOIN equalities, GROUP BY keys, DISTINCT, the set operations and declared
  `unique(...)` keys. NULL rules do not change.
- **Order.** Floats order by real value; `-0.0` and `0.0` tie, and tied rows
  have no promised relative order.
- **Merged rows.** GROUP BY, DISTINCT, UNION DISTINCT and INTERSECT/EXCEPT
  are exact about which classes of `==`-equal rows appear and how often. Each
  merged row carries the value of some member of its class; which member is
  unspecified. A group key, DISTINCT row or set row whose class holds both
  `-0.0` and `0.0` may therefore show a zero sign that some of its members do
  not have. A class whose members share one sign shows that sign.
- **Aggregates.** `count_distinct` counts `==`-classes, so `-0.0` and `0.0`
  count once; a `min` or `max` whose extreme class holds both zeros shows the
  value of some member, as a merged row does. A `sum` that is zero is `0.0`,
  also of rows that all hold `-0.0`.
- **Arithmetic.** `+`, `-` and `*` give Python's binary64 result, the sign of
  a zero included (`0.0 * -2.0` and `-(0.0)` are `-0.0`, `x - x` is `0.0`). A
  result outside binary64 is not a value: project SQL on PostgreSQL fails the
  statement with SQLSTATE 22003 instead, and also fails it where a product of
  two non-zero values rounds to zero, which Python gives as `0.0`. As for an
  `Int` operation ([Aggregates and grouping](#aggregates-and-grouping)),
  whether and when PostgreSQL fails such a statement depends on the
  execution plan: a value that the plan may leave uncomputed, such as that of
  a `let` that no output reads or of a WHERE condition beside another, need
  not fail it. SQLite SQL of a project or a single file [checks each
  result](spec/sqlite-project-v1.md#checked-float-results) and fails the
  same statements. SQL for MySQL, a project's and a single file's, fails the same
  statements with error 1690 (SQLSTATE 22003), `*` under
  [a guard](#mysql-float-arithmetic-cell). It never returns an infinity or a
  wrong value. Project SQL folds
  `+`, `-` or `*` of two Float literals when it is emitted, on both targets
  and under both literal policies, and a folded result outside binary64, or
  a folded product of two non-zero literals that rounds to zero, is BLOCKED
  with `PIE-B1002` `float_result_out_of_range`. A subnormal product, a product
  with a zero factor and a sum or difference that is exactly zero keep their
  value. `/` gives the binary64 quotient where the divisor is not zero, and
  otherwise fails the statement, as [its rules](#float-division) state.
- **No later step can tell.** Every Float operation Pietto admits gives
  `==`-equal results for `==`-equal inputs. So no later filter, comparison,
  group key or set operation can tell which zero a merge kept; only the
  shown value's sign can differ.
- **Transport.** Projection, `let` carry, WHERE and JOIN filtering, ORDER BY,
  LIMIT and UNION ALL keep the stored bits, so the sign of a zero survives. On
  DuckDB 2.0.1 a `qualify` that keeps the first rows by `row_number()` over one
  ascending key may show a `-0.0` as `0.0`.
- **Literals.** In project SQL a Float literal is a typed binary64 carrier and
  `-0.0` is a real negative zero. Single-file PostgreSQL also keeps that
  sign in a typed VALUES cell by casting text to double precision. In
  ordinary single-file expressions, PostgreSQL and MySQL emit the SQL number
  `-0.0`, which arrives as `+0`. A negative zero can also come from stored
  data or from negating or multiplying a Float field. In a
  [SQLite single file](#sqlite-single-files), negating a stored positive
  zero returns negative zero and taking its absolute value returns positive zero.
- **Identity.** A literal's or a bound parameter's identity is its bits:
  `-0.0` and `0.0` are different literals and different bindings, which
  compare equal.

GROUP BY, DISTINCT and PARTITION BY over a Float keep the target's own clause
on PostgreSQL, DuckDB and SQLite, which puts `-0.0` and `0.0` in one group and
shows one member's sign as the key.

<a id="mysql-float-keys"></a>**MySQL's `Float` keys.** MySQL 8.4.12
and 8.4.13 can keep `-0.0` and `0.0` apart in an internal temporary table: beside a
`VARCHAR(1000)` or wider key, and in a session that sets
`internal_tmp_mem_storage_engine` to `MEMORY`, which is not the default. So the
MySQL SQL of both modes gives such a table one zero:

- a GROUP BY or PARTITION BY key `x` is written `x + 0e0`, which turns `-0.0`
  into `0.0` and keeps every other value. A `Float` that MySQL holds as a
  `DECIMAL`, such as a column `half = 1.5` of a relation of the file, has one
  zero and stays a plain key;
- an output that shows the GROUP BY key is `ANY_VALUE(x)`, the value of some
  row of the group, so a group whose rows are all `-0.0` shows `-0.0`; a
  single-file `having` reads the key as `MIN(x)`;
- a `select distinct` with a Float column is the GROUP BY of all its columns,
  written the same way, and so is a Float in a single-file
  `count_distinct(a, b)`;
- ORDER BY keys, of a relation and of a window, get no `+ 0e0`, as MySQL's
  sort key writes both zeros alike. In a statement that groups by `x`, a
  `select distinct` included, an ORDER BY, that of a window too, reads
  `ANY_VALUE(x)`; elsewhere it reads `x`.

MySQL cannot read the groups of `x + 0e0` from an index on `x`. In a
measurement of 200,000 rows a GROUP BY of an indexed column took 54 ms in place
of 24 ms, and one of a column without an index 64 ms in place of 63 ms.
<a id="mysql-float-equality"></a>MySQL compares two Float columns by value, but
it finds a Float in a temporary table in `MEMORY` by its bits, where `-0.0` and
`0.0` differ, and a semijoin that it stores in one beside a `VARCHAR(1000)` key
returned outer rows twice. Where MySQL may look one side of an equality up in a
table that it fills for the statement, the SQL of both modes therefore compares
the sums with zero, which are `0.0` for both zeros. A project writes
``(`t0`.`c1` + 0e0 = `t1`.`c1` + 0e0)`` and a single file
``(`o`.`x` + 0.0) = (`a`.`x` + 0.0)``. That holds

- over the rows of a relation that MySQL stores
  ([which ones](#mysql-relations-that-a-statement-reads-twice), and those kept
  [apart from a LATERAL table](#mysql-joins-beside-a-lateral-table)), read at once
  or through relations that MySQL merges, for each `==`, `!=`, `same_value`, `in`
  or `not in` that reads one of their Float values, also beside a literal or a
  parameter, and for a range that reads one, `a <= x <= b` or `x <= a <= y`,
  which MySQL looks up where both bounds are one value;
- inside an `any(...)`, a let with `capture` lines or a LATERAL one, for an
  equality, or a list of `in` or `not in`, that compares two operands that each
  read a row, or that reads the row outside, also beside a constant, such as
  `a.x` in `any(o.id == a.id and a.x == 0.0 for o in b)`; and for a range of
  that row's value between two constants. A single file keeps the column where
  each constant is a literal, as in this example;
- beside an operand that reads another relation, such as `scalar r.x`, where
  the other operand reads a row.

Each operand of such a comparison takes the zero, a constant and the bounds of
a range too, because a constant can be `-0.0`. A single file also compares a
Float with an `Any`, an Int or a Decimal column, which it
[casts to DOUBLE](#mysql-comparisons-of-two-types), and adds zero to the Float
and the `Any` alone: in an `any(...)` also to a constant such as `-Float(0)`
beside such a column of the row outside. An `Any` in a range with one Float bound and one
of another type takes no zero: MySQL SQL tests it with each bound apart, and the sum of a
text or a date is another value than the one that the other bound meets. A DECIMAL has no
`-0.0`, so a Float that MySQL computes as one takes no zero, nor does a Float literal, as
a single file writes `0.0` as one.
MySQL makes no semijoin table with such a literal as the key of a Float, so in an
`any(...)` of a single file the row outside keeps its column where it is compared
with literals alone, unless MySQL stores that row's relation.

In a project `x in r` and `x not in r` always compare the sums, also for a
literal `x`. Any other equality over the rows of source tables, joined or not,
compares the columns, so MySQL can use an index on them, but for the
[tests of a zero](#a-float-equality-that-mysql-answers-from-an-index) in a statement
with an order. That includes, in an
`any(...)` or a let, the rows of the source table that it reads beside a
constant: `o.x == 0.0` in `any(o.id == a.id and o.x == 0.0 for o in b)`. MySQL
uses no index for a sum: an `any(o.x == a.x for o in b)` reads all rows of `b`
once, or for each row of `a` where nothing else ties the two. Add an equality
of an `Int` or `Text` key where there is one, or compare in a JOIN. Write a test
of the row outside before the `any`: `a.x == 0.0 and any(o.id == a.id for o in b)`
keeps its column. Any other ordering comparison finds nothing by its bits and
keeps the column.

<a id="a-float-equality-that-mysql-answers-from-an-index"></a>**A `Float` equality
that MySQL answers from an index.** MySQL 8.4.12 and 8.4.13 keep `-0.0` and `0.0` as two keys of an index. Where
they read an index backwards for an ORDER BY, or look a MIN or a MAX up in one, an equality
with one zero misses rows that hold the other zero, without an error. In a
statement with an `order by`, a `min` or a `max`, in any of its relations, both modes
therefore write a test that a `Float` equals a value which can be zero in another way
(a project writes the sums with `0e0`):

| Test, in a place that keeps or drops rows | MySQL SQL |
| --- | --- |
| a column beside a constant which is zero or which MySQL computes: `x == 0.0`, `x in (0.0,)`, `not (x != 0.0)`, `same_value(x, 0.0)`, `x == abs(0.0)` | `x >= 0.0 AND x <= 0.0` |
| in a project, a column beside a header parameter, or beside a literal that `bind-safe` makes a `?`: `x == wanted` | `x IN (?, NULL)` |
| two columns, as in a JOIN: `o.x == t.x` | `o.x >= t.x AND o.x <= t.x AND o.x + 0.0 = t.x + 0.0` |
| any other pair of which one reads a row: `coalesce(x, 1.5) == 0.0`, `x == abs(y)`, `same_value(x, y)`, `same_value(x, nullif(0.0, 0.0))` | `COALESCE(x, 1.5) + 0.0 = 0.0 + 0.0` |
| a range whose bounds can be one zero: `0.0 <= x <= 0.0`, `0.0 <= x <= y` | `x >= 0.0 AND x <= y` |
| such a range of a computed value that reads a row or, in a project, of one with a header parameter: `0.0 <= abs(x) <= 0.0`, `x <= wanted <= y` | `ABS(x) BETWEEN 0.0 AND 0.0 + 0.0` |

A test that compares the sums [already](#mysql-float-equality), such as `x in r` in a
project or two columns in an `any(...)`, keeps them.

A place keeps or drops rows where it is a `where`, a JOIN's `on`, a `qualify`, the
condition of an `any(...)` or, in a project, a `having`, also under `and`, `or` and
`not` there. The order of a window counts in a project. In a single file a computed
group key counts, and a key that a `having` reads, for MySQL can read either by a MIN.

Two bounds need not be written alike to be one value for MySQL: it computes both, or it
merges a relation that gives one column two names. So a range keeps its BETWEEN only
where a bound is a literal other than zero or holds a header parameter, as in
`0.0 <= x <= 5.0`. Everything else keeps its SQL too: a test with another literal, such
as `x == 5.0`, `x != 0.0`, a single inequality, a test that is a SELECT item or an
argument, and every statement without such an order.

A sum uses no index. The other forms use one of the column, but MySQL then reads every
row that holds the value, also for a MIN or a MAX, and sorts what it finds: over 500,000
rows, `max(id)` takes 0.3 ms with 400 zeros and 18 ms with 50,000. A header parameter,
and a literal that `bind-safe` makes a `?`, pays this for each value and not only for a
zero, since one text serves all. Where 50,000 rows hold `5.0`, `max(id)` where
`x == wanted` takes 14 ms and not the 0.1 of a lookup. An index `(x, created)` no longer
gives the latest of these rows without a sort: 18 ms and not 1.5. An interval lookup
`lo <= wanted <= hi` uses no index of `hi`.

In a single file a source without a shape does not say which columns are Floats. Such a
column counts as one beside a number, a text that reads as zero, such as `"0"`, or a
column that a relation below computes as such a number or text, as `zero = 0.0` and
`off = "0"`. It can also be a date, a YEAR or an ENUM, whose sum is another value. So no
sum reads it in an equality: `x == zero` is the range `x >= zero AND x <= zero` alone, and
`same_value(x, zero)` that range `OR (x IS NULL AND zero IS NULL)`. Two columns of no stated
type keep `a = b`, for they may be texts. A range of one between two different numbers keeps
its BETWEEN, `x BETWEEN 0 AND (zero + 0.0)`. One has no form where only one bound is a
number, or between two different text literals, as in `"0" <= x <= "0.0"`.

MySQL reads no range from an index of an ENUM or a SET, so over such a column the range
reads the whole table. Where 400 of 500,000 rows match, the test takes 160 ms on an ENUM
and 220 on a SET, and a lookup of the value 2; the latest five by `id` take 2 to 3 ms and
not 0.3. Give the source a shape that declares the column as `Text`, and `x == "0"` stays
`x = '0'`.

An `Any` field counts as such a column too, with two differences. Beside a `Float`, MySQL
SQL [compares both as DOUBLEs](#mysql-comparisons-of-two-types), so the forms of the table
hold. And two columns, one of them an `Int` or a `Decimal`, keep the sums beside the range
for the hash of a JOIN, unless a relation below computes one of them as a constant.

A range writes its value twice, and `same_value` three times. Where such a test, beside
a value of no stated type, holds an `any(...)` within another `any(...)`, it is therefore
`COALESCE(a = b)`, which holds each once. MySQL computes it for every row, without an
index: where 400 of 500,000 rows match, in 155 ms, and 2 as a range. With one level of
`any(...)` the test stays a range.

A source table of `ENGINE=MEMORY` with an index on the `Float` still finds a zero by its
bits, in every statement, also in one without an order. Pietto cannot tell such a table.

MySQL project emission emits a Float key of GROUP BY, `select distinct`,
`partition by` and a window's `order by` wherever PostgreSQL project emission
does, but for the keys of the next paragraph, with the
[keys above](#mysql-float-keys): beside any other key, in any
order, under JOINs, HAVING, QUALIFY and named windows, over an upstream query,
and for a window `percent_rank` or `cume_dist` result. The forms matched
PostgreSQL 18.6 on MySQL 8.4.12 under 30 settings, `MEMORY` tables and tables
forced to disk among them. What the program holds beside the key keeps its own
rules, those of its [arithmetic](#mysql-float-arithmetic-cell) among them. A key over a Float `sum` or `avg` can
group rows on one database that differ in the last digits on the other, as
[rounding follows the order of the rows](#float-totals). `count_distinct(x)`
reads one Float field. A project `count_distinct(x, y)` with a Float and a
relation ORDER BY of a `percent_rank` or `cume_dist` result stay refused.

A `Float` key that comes from a `stddev`, `variance`, `pvariance` or `pstdev`
result is refused in a MySQL project, PIE-B1003 `variance_key_not_admitted` at
the key: read as it is, through other relations, JOINs, UNION ALL or a `scalar`
read, or within a computed `Float`, such as `coalesce(v, 0.0)`, `v / 2.0`,
`max(v)`, `lag(v)` or `1.0 if v > 0.5 else 0.0`, whose test reads it, or a
window whose PARTITION BY or ORDER BY does. So is a
UNION DISTINCT, INTERSECT or EXCEPT with such a `Float` column. Each
database sums the squares in its own way. Ten rows of `0.1` have the deviation
`0` on MySQL and about `9e-18` on PostgreSQL, so two groups that are equal on
one can differ on the other. Take the GROUP BY key of the relation that
computes the deviation instead. A `select distinct` of the one column,
`count_distinct(v)`, a relation's ORDER BY and a key of another type, such as
the test `v > 0.5` itself, emit as before, and so does a single file; their
rows can differ between the databases in the same way.

<a id="mysql-float-arithmetic-cell"></a><a id="mysql-float-wider-cells"></a>MySQL
emits `Float` `+`, `-`, `*` and the signs wherever PostgreSQL does, in a project
and in a single file: in a SELECT item, a `let`, a WHERE, a JOIN's `on`, an
ORDER BY key (in a project, one that names a `let`), a `qualify`, a function or
aggregate argument or a `def`, over any relation, nested in one another and beside any
other form (`x + y`, `-(x * y) - 1.0`, `let t = x * 2.0`, `where t + y > 0.0`), but for
a `percent_rank` or `cume_dist` result as an operand in a project, PIE-B1003
`float_operand_not_admitted`, with a sign `sign_operand_type_mismatch`. In an
earlier release a project admitted a list of statements only. So does a
[key](#mysql-float-keys) of GROUP BY, DISTINCT or a window that such an operation computes.

MySQL's own `+`, `-` and `*` raise error 1690 (SQLSTATE 22003) where a result
leaves binary64, as PostgreSQL raises 22003. Where a product of two non-zero
values rounds to zero MySQL alone returns `0.0`, so `x * y` stands under a
guard whose `BIGINT` branch raises error 1690:

```sql
CASE WHEN (x * y) = 0 AND x <> 0 AND y <> 0
     THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED)
     ELSE (x * y) END
```

In a statement with a LEFT, RIGHT or FULL JOIN the guard has
[another form](#filtered-values), a factor that is 1 or fails. `+`, `-` and a sign
need none: a sum or difference is `0.0` only when it is exactly zero. A [quotient](#float-division) has a guard of the same shape. Where
an operand is itself a product or a quotient, its guard stands once, in the
operation that the outer guard computes first, and the outer guard's later reads
of the operand are the bare operation. So n products and quotients nested in one
another have n guards, and fifty in one chain are a statement of some 40 KB. A
function whose SQL writes its argument several times, such as `min` or `max`, may
write the guard more than once: a project does so in each copy but those of `round`,
while a single file leaves it out of a copy that `round`, `min`, `max` or a
conditional reads after the server has computed the guarded one. When two
operations of one row fail for different reasons, either may be the one that the
error names.

A single file writes the guard around a product that PostgreSQL and MySQL both
compute as a `DOUBLE`, but not where one factor is written as a number of 1 or more
(`price * 1.1`), which cannot round to zero. A product that is exact on PostgreSQL
cannot fail there and has none: one of MySQL DECIMALs, as in `amount * 1.0`, or one
of an `Int` field and a number, as in `quantity * 0.00001`.

The guard reads each operand several times, so in a project two kinds of operand
of `*`, at any depth, are refused:

- PIE-B1003 `float_operand_parameter_not_admitted`: one that reads a header
  parameter or a bind-safe `?`, which is one read. Name it in a `let`, which the
  guard can read again: `let r = p`, then `x * r`. A JOIN's `on`, a `qualify` and a
  relation `let` with `capture` lines read no such `let`. There select it as a column
  of a relation `let`, `let w:` with `from t` and `select id, x, r = p`, and read `w`
  in place of `t`; a literal can also be a column of a table. A `def` holds no `let`:
  take the literal there as an argument and pass it `r`. An aggregate takes no
  such `let` beside it (PIE-S2310): in place of `sum(x) * 0.5`, select `s = sum(x)` in
  a relation `let`, which may read a header parameter, and write `s * r` where the
  query reads it. `+`, `-` and a sign take a
  parameter as it stands.
- PIE-B1003 `float_operand_relation_not_admitted`: one that reads another relation
  by `in`, `any`, `exists` or a `scalar` that reads the row outside it. Select that
  read as a column of a table first and multiply the column. A relation `let` can
  hold it in place of the table, also where the other relation reads a header
  parameter, but not an `any(...)` or the read of a relation with `capture` lines.
  Where one with `capture` lines reads a header parameter, no table can hold it
  either: write the product in each branch, `x * 0.5 if exists r else x`, or that of a
  `scalar` inside the relation.

A `scalar r.field` that reads no row outside it may stand as an operand, and then
each read of the guard reads `r`. Where MySQL stores `r`, as it does a grouped,
DISTINCT, limited or windowed relation or one with an `any(...)` in an output, it
computes `r` once [for all of them](#mysql-relations-that-a-statement-reads-twice).

MySQL may count a row without computing an argument that it types
non-nullable, as over a non-null field's column or a `NOT NULL` column that
a nullable declaration describes, which the contract allows, while
PostgreSQL computes the argument and fails the statement where it
overflows. So MySQL project SQL writes the argument of a `count` of a `Float`
operation as `CASE WHEN TRUE THEN e END`, which MySQL types nullable and
computes on every row it counts whatever the column's nullability:
`n = count(x - 2.0)` is `COUNT(CASE WHEN TRUE THEN (x - CAST(2.0e0 AS
DOUBLE)) END)` on MySQL and `COUNT((x - CAST('2.0' AS pg_catalog.float8)))`
on PostgreSQL, and both fail the statement where the argument overflows on
a row it counts. A single file writes the argument alone, so there MySQL may count
such a row where PostgreSQL fails. A `count` of a `let` over the operation, as a `count` of an
`Int` operation, needs only to know whether the value is None: MySQL may not
compute it, and then does not fail.

## Data rules

A `check` block declares a rule about the rows of a relation. Its body is the
clauses of a query body, `from`, JOINs, `let`, `where`, `group by`, `select` and
`having`, and its last line is `ensure CONDITION`. Every row of the body must
make the condition true: a row where it is false or None violates the check, so
a condition over a field that may be None says so, as in `x is None or x > 0`.

```pietto
shape Order:
    o_orderkey: Int
    o_totalprice: Float

shape Line:
    l_orderkey: Int
    l_extendedprice: Float
    l_discount: Float
    l_returnflag: Text

source orders: Order = postgres.table("orders")

source lineitem: Line = postgres.table("lineitem")

relationship LineOrder(l: Line, o: Order):
    l.l_orderkey == o.o_orderkey

check lines_have_orders:
    from lineitem
    ensure any(LineOrder(lineitem, o) for o in orders)

check one_row_per_order:
    from orders
    group by o_orderkey
    ensure count() == 1

check positive_net:
    from lineitem
    let net = l_extendedprice * (1 - l_discount)
    where l_returnflag != "R"
    ensure net > 0

check net_output_is_positive:
    from lineitem
    select net = l_extendedprice * (1 - l_discount)
    ensure net > 0
```

A check groups when it has `group by`, or an aggregate such as `count()` in
its `select` or condition, which makes the whole body one group; a window, such
as `sum(x) window(partition by k)`, does not group. Without grouping, the rows
of a check are the rows after its last `where`, and the condition reads what
that `where` reads, the `let` names included, and the outputs of the check's
`select`: each output as the value it selects, as `net_output_is_positive`
reads `net`, and a window output as its value after the window, as in
`ensure rn == 1` after `rn = row_number() window(...)`. An output named like an
input field is ambiguous there, PIE-S2102 as in an ORDER BY, unless it selects
that very field. A condition that reads a window output is tested after the
window, as a `qualify` is, where `any(...)`, `now()`, the `exists`, `scalar` and
`in` relation reads and a nested relation field, in the condition or in an
output it reads, are PIE-S2808: select the window in a query, and check that
query's rows. With grouping, the rows are the groups after `having`, and
the condition reads their group keys, the outputs of the `select`, and
aggregates and group tests such as `count() == 1` and
`any(o.x > 0 for o in group)`; reading anything else of the rows is
PIE-S2808, whose message lists the keys and outputs a group has.

A check body has no `order by`, `limit`, `qualify`, set operation, `values` or
relation `let`, which the parser refuses where they stand, and no
`select distinct`, which it refuses at `distinct`. A check is not valid,
PIE-S2808, when its condition is not `Bool`, when a grouped condition reads
outside its groups, when a condition after a window holds one of those, or
when its `select` holds a `collect` output or selects a nested relation field:
the rows of a check are relation rows. Any other
error of its body or condition is the error the same clauses have in a query,
such as PIE-S2102 for a name the condition cannot read. The outputs that the
condition reads, once for each read, count toward the
[1,000,000 nodes](#expansion-limit) that expansions may add (PIE-S2399). A check may
be as large as the same query; where it is not, as for a condition deeper than a WHERE of
that file or project may be (PIE-S2006 in a query), the analysis of the checks
fails as a whole, and every check of the file or project is PIE-S2808. A check
reports no SQL emission warning, since no command emits a check yet, and no
WHERE warning PIE-S2383 at its condition or at an output it reads, which drops
no row: a row that a LEFT JOIN did not match is a row of the check, and violates
it where the condition is None.

A check is checked with its file or project: `pietto check` and
`pietto check --project` report its errors where they stand, and every other
command that checks a file or project, `emit-sql`, `explain`, `capabilities`,
`export-dbt`, `emit-change`, the compile APIs and the editor server, refuses a
file or project with an invalid check as `check` does. `pietto fmt` formats a
check as a query body. Checks have a namespace of their own, so no `from`, JOIN
or `any` reads a check and no module imports or exports one. A check may not
take the name of another check or of a table or query of its module, or of any
module of a `schema_version = 1` project, whose modules share one namespace,
PIE-S2001 (``Duplicate symbol name in check namespace: NAME``), so a name
selects one rule. Checks in a package's module travel with the package. This
release checks checks and lists them as editor symbols; no command emits or
runs one, and no query's SQL or result depends on one.

A check of the form `from S` and `ensure any(R(S, p) for p in P)`, with `R` a
relationship whose body equates fields of its first parameter with fields of
its second, states that every row of `S` has a match in `P`: its form is
`references`. The condition may first allow None in the child fields of that
correspondence, as in
`ensure lineitem.l_orderkey is None or any(LineOrder(lineitem, o) for o in orders)`.
The form is recognized from the check as written, never searched for; any
other check has the form `query`. No compiled statement relies on a check.

Besides the checks a module declares, its declarations imply rules, each
named by its declaration. For each source with a shape, in source order:
for each field in field order, `SOURCE.FIELD.not_null` where the field's type
admits no None, `SOURCE.FIELD.type.ALIAS` for each type alias in the field's
alias chain that declares an `ensure`, from the field's own alias down, and
`SOURCE.FIELD.enum.ENUM` for a field of an enum type; then each `unique(...)`
key as `SOURCE.KEY` and each `check(...)` item as `SOURCE.ITEM`, in item order.
The checks the module declares follow, in source order. A rule's name has a
dot, which no declared name has, so the two never collide. A type alias's
`ensure` constrains values, so its rule holds where the field is None; a shape
`check(...)` is taken as written and holds where its condition is true, as a
check's does, so a field that may be None needs `x is None or` in it.

## Sources and relations

A source optionally names a shape and retains a connector expression without
executing it:

```pietto
shape User:
    id: Int
    email: Text | None

source users: User = postgres.table("public.users")
```

In single-file mode the connector string names one table: `"users"`, or with
exactly one dot `"<schema>.<table>"`, where the schema is a PostgreSQL schema
for `postgres.table` and a MySQL database for `mysql.table`. A `sqlite.table`
string names a bare table only, so one with a dot fails `check` with
`PIE-S2306` at the string ([SQLite single files](#sqlite-single-files)).
`emit-sql` quotes each part separately, so the source above emits
`FROM "public"."users"`.
PostgreSQL emission refuses any identifier, including an output name, longer
than 63 UTF-8 bytes with PIE-B1000, because PostgreSQL would truncate it. A
string with more than one dot or an empty part fails `check` with `PIE-S2306`
at the string, except that an empty `mysql.table("")` keeps its existing
`PIE-S2306` on the whole connector call. A `mysql.table` part that project
SQL emission would refuse to name, one that ends with a space or holds `/`,
`\` or a character outside the Basic Multilingual Plane, such as
`"app.users "` or `"𠀀.users"`, also fails `check` with `PIE-S2306` at the
string. `check` knows no dialect, so a file that declares such a source
fails `emit-sql` for PostgreSQL too, even when no statement reads it. A
string with a part that holds NUL or has more than 64 characters passes
`check` even when its other part would fail it, and MySQL emission refuses
it with PIE-B1000. An argument that is not a string
literal also fails single-file `check`: a bare unquoted name such as `users` with
`PIE-S2102`, and an unquoted dotted name such as `public.users` or another
expression with `PIE-S2306` at the argument, unless the connector call already
has an error of its own: an unknown connector, or `postgres.table`,
`mysql.table` or `sqlite.table` without exactly one argument, fails
single-file `check` with `PIE-S2306` on the whole call whatever its arguments
are, and so do one of the three with a non-`Text` argument such as `1` and a
`mysql.table` with a `Text` argument that is not a string literal, such as
`concat("a", "b")`, unless an argument reports an error of its own such as
that `PIE-S2102`; where defs are available, a call of a `def` there is
PIE-S2397 instead (see [Inline functions](#inline-functions-def)). Project
mode does not split or interpret the name, although its check still rejects
an empty `mysql.table` string; project SQL emission takes the physical
relation from its emission contract. An explicit-module project also knows
`sqlite.table`, whose one argument is a non-empty string literal: any other
argument fails `check --project` with `PIE-S2306` `Invalid source connector
arguments for sqlite.table` on the call, except one of unknown type, which
reports only its own diagnostic, as for `mysql.table`, and a string with a
dot passes that check. Only `emit-sql --project --dialect sqlite` admits such
a source, in the forms of [SQLite projects](#sqlite-projects); PostgreSQL,
MySQL and DuckDB emission refuse a statement that reads it with `PIE-B1001`
`source_family_mismatch`, as a source of another family. A
legacy-flat project does not know `sqlite.table` (`PIE-S2306` `Unknown
source connector: sqlite.table`).

An explicit-module project also knows `duckdb.arrow("key")`, the source of
the limited DuckDB path: one Arrow table that a program supplies when it runs
the query with `execute(route="duckdb_arrow")`. Its one argument is a
non-empty string literal, used exactly as written, which names that table;
any other argument fails `check --project` with `PIE-S2306` `Invalid source
connector arguments for duckdb.arrow` on the call, except one of unknown type,
which reports only its own diagnostic, as for `mysql.table`; `pietto fmt`
keeps the spelling. A single file or a legacy-flat project does
not know it (`PIE-S2306` `Unknown source connector: duckdb.arrow`). Only
`emit-sql --project --dialect duckdb` admits such a source, in the forms of
the [DuckDB Arrow route](spec/duckdb-arrow-route-v1.md).

Tables and queries share this ordered clause shape:

```text
from
let input = relation / JOIN / ordered existence filter (zero or more)
let value = expression / let name = window(...) (optional, before the tail)
where (optional)
group by (optional)
select
having (optional)
qualify (optional)
order by (optional)
limit (optional)
```

```pietto
shape User:
    id: Int
    email: Text | None

source users: User = postgres.table("users")

table active_users:
    from users
    let normalized = lower(trim(email))
    where email is not None
    select:
        id
        normalized_email = normalized
    order by:
        id
    limit 100
```

After `select` one name rule applies. `select` may list a `let` name directly,
which outputs the binding's value under that name: `let total = price_cents *
quantity` then `select id, total`. A single file does so in a relation without
GROUP BY, and in one with GROUP BY for a computed `let` it groups by or a
`let` that renames a field it groups by (see Aggregates and grouping);
`state` after `let state = status` beside `group by id` is PIE-S2329 at the
binding.
Outside a grouped query an `order by` key reads input fields and `let`
bindings, and a key written as one name alone may also name a SELECT output,
which it then reads: `select id, total = price_cents * quantity` then `order by
total desc`. Only a whole key names an output, as in a grouped query, so
`order by total + 1` reads no output. A key that names both an input field and
a SELECT output of another value, a selected window result included, such as
`quantity` after `select quantity = quantity * 2`, is ambiguous (PIE-S2102):
write the input field with its input name, `order_lines.quantity`, or give the
output another name. An output of that same field, such as `quantity`,
`quantity = order_lines.quantity` or a `let` name bound to that field, reads
the same value and is not ambiguous. Emission restates the SELECT output that
a key names, as it inlines a `let` value. For two `Int` fields in a single
PostgreSQL file, `order by total` emits
`ORDER BY CAST("price_cents" AS bigint) * "quantity"`.
A selected window result is ordered by its output
name, or by its position in the SELECT list beside an unaliased item or, on
MySQL, beside another output whose name differs from it only in case. Over an
input row of unknown type, such as a source without a shape, no key is
ambiguous: a key named alone that is a SELECT output of that exact name reads
that output and is emitted as a selected window result is; any other key, a `let` name
bound to a field included, reads the input field, which emission qualifies
where a SELECT item would capture it, as described below. In a query without GROUP BY, a key that is a bare constant once
`let` names and signs are inlined, such as `label` with `let label = "x"` or
`-1`, is PIE-S2380, even from a source without a shape, because SQL reads an
integer as a column position and PostgreSQL rejects other bare constants; so
is a key that names a SELECT output whose value is such a constant, such as
`flag` with `select flag = 1`, over an input row of known type. A computed
constant such as `1 + 1` sorts nothing and is accepted. In a query with
aggregates and no GROUP BY, a key that reads an input field outside an
aggregate is PIE-S2380 too, also from a source without a shape, where any name
that no `let` binds is an input field, while a key that names an aggregate
output is accepted (`order by n` with `select n = count()`). In a single
file, a JOIN relation whose projections are all aggregates, without GROUP BY,
instead refuses the entire ORDER BY clause with PIE-S2334; an EXPLICIT_MODULES
project refuses that relation with PIE-S2333, naming the repeating JOINs when
an aggregate may read rows that a JOIN repeats. A JOIN relation that mixes an
aggregate with another projection, a window included, and whose aggregates
have no error of their own reports PIE-S2312,
the errors of its other SELECT items and QUALIFY and the errors of each key as
above, in a single file and in a project (see PIE-S2312 and PIE-S2380 in the
[diagnostics](spec/diagnostics.md)), also where a project relation's
`let:` clause or WHERE is refused, such as by a `let` name that is also a
SELECT output name (PIE-S2329), by an unknown or ambiguous field in a `let`
value or WHERE or by a type error in WHERE: it reports them beside that
refusal, as a single file does.
A grouped key stays PIE-S2321. When a SELECT item would capture a key that is
a bare input field once `let` names and SELECT output names are inlined (an
output of the same name, which MySQL compares case-insensitively, or any
unaliased item, which PostgreSQL and MySQL each name by rules of their own),
the emitted SQL qualifies the key with the name FROM already gives the input,
as in `FROM "sales"."orders" ... ORDER BY
"orders"."amount"`; the FROM clause is unchanged. MySQL documents that it
looks every ORDER BY name up among the SELECT output names first, so on MySQL
such an input field inside a key's expression is qualified the same way:
`order by later` with `let later = amount + 1` and `select amount = id` emits
``ORDER BY `orders`.`amount` + 1``. PostgreSQL reads the input field inside
an expression. For `amount: Int` in a single file, it emits
`ORDER BY CAST("amount" AS bigint) + 1`. On MySQL, a key
that is an enum field over a MySQL `ENUM` column sorts by the column's
declaration order, as a PostgreSQL enum sorts, but a key computed from enum
values, such as `nullif(status, old_status)`, `coalesce(old_status, status)`
or a conditional of them, sorts by label text, also in a window's
`order by`, as MySQL returns such a value as a string: a known limitation,
to be designed after the freeze (PL.133). A comparison of enum values with
`<`, `<=`, `>` or `>=` compares label text on MySQL too, where PostgreSQL
compares declaration order, so its result can differ between the two
dialects: the same known limitation (PL.133 (5)).
Single-file
lowering inlines a `let` binding wherever a relation expression reads it, so an
expression that reads bindings and would exceed 768 nested levels or 100,000
expression nodes once they are inlined fails `check` with PIE-S2328. A
conditional or `in` list counts two levels, a function call three, and each let
substitution, a plain alias `b = a` included, one more; a `def` call counts as
its expansion, and a binding that nothing reads is not counted. An expression
written inline is bounded only by PIE-S2006 (450 nested levels, see
Expressions), and moving it into one binding read as `y = v` keeps it accepted.
Emission has [limits of its own](#statements-too-large-for-the-server), which
count chained tables and a project's bindings as well.
A `let` name has the type of its value written where it is read, as
emission inlines it: a name whose value is `None`, directly or through other
names, takes its type from where it is read, as `None` does, and over a
source without a shape a name has its binding's type. A binding is typed the
same way with the earlier names it reads, so its errors are reported in the
binding, at their own positions, whether or not anything reads it: with
`k = None` and `j = coalesce(k, 1)`, `j` is an `Int` that is never None, as
`coalesce(None, 1)` is, `d = len(j)` is PIE-S2104 in the binding and
`v = lower(j)` is PIE-S2104 at `lower`; over a source without a shape, with
`w = n is None`, `-w` is PIE-S2105. A cast of a name whose binding has an
error of its own reports only that error, as the cast of the value written
by hand does. An EXPLICIT_MODULES project types `let` names the same way,
with or without JOIN inputs, but a relation there with a binding of unknown
type, such as `k = None`, still fails closed: `check --project` may report
PIE-S2333 at the table or query even when nothing in it is ill-typed, as it
does with JOIN inputs, a GROUP BY or `select distinct`, and
`emit-sql --project` blocks one that passes `check --project` with
PIE-B1003.
A project may also select a `let` name directly in a relation with GROUP BY
(see Aggregates and grouping). LEGACY_FLAT projects check the ORDER BY rule
above as a single file does. An EXPLICIT_MODULES project reports the
ambiguous ORDER BY key above at
`check --project` (PIE-S2102). In a simple query over one source, project
SQL on PostgreSQL, MySQL, DuckDB and SQLite also admits these final keys.

- With an `Int` field in the selection, use one operation on that field,
  such as `select id, amount` followed by `order by -amount, id` or
  `order by amount + 1 desc, id`. The field read must match a direct read
  in the selection. The binary operations are `+`, `-` and `*` with a
  nonnegative `Int` literal on the right.
- Give a direct `Int` read or one such calculation a unique name and use
  that name as the whole key. For example, `select id, fee = amount + 1`
  followed by `order by fee, id` orders by the selected value. Writing
  `order by -fee` would instead require an input named `fee`.

Use the first form without a JOIN, grouping, windows, DISTINCT or a scalar
`let`. The query can read header parameters elsewhere, but the number beside
the key's field is a written literal. In the second form it can be an `Int`
parameter on PostgreSQL, MySQL and DuckDB (`select id, fee = amount + step`
with `order by fee, id`). SQLite must
prove that every intermediate fits a signed 64-bit
integer. On the other three targets, overflow can fail the statement.
Ascending keys put NULL first on MySQL and last on the other three targets.
Descending reverses this. To put NULL last on MySQL, order by the test
first: `order by x is None, x` in a single file, or in a project
`let missing = x is None` with `order by missing, x` (a project refuses the
test written as the key with PIE-B1003 `order_expression_not_admitted`).
A grouped query takes neither form (PIE-S2321): order its rows in a query
that reads it with `from`. For a stable order, end with a unique
tie-breaker.

For other SELECT outputs besides selected window results, without JOIN inputs
`check --project` accepts such a key and `emit-sql --project` blocks the table
or query with PIE-B1003 `order_by_evidence_missing`, and with JOIN inputs, or
without them in a relation that a project completes itself, such as one with
`any(...)` or QUALIFY, or a relation `let` or a table or query that selects a
value other than a field, without GROUP BY or aggregate, that a JOIN reads or
that a relation with JOIN inputs reads with FROM, `check --project` reports the
key with PIE-S2102. In each case compute the value in an earlier query, or in a
`let` block where it reads a header parameter, and order by its column in a query
that reads that one with `from`. Two values have no such way: on DuckDB any in a
query with a header parameter, beside which its project SQL reads no earlier query
and no `let` block, and in a `let` with `capture` lines one that reads a captured
field. On PostgreSQL and MySQL, and on DuckDB without
a JOIN, a `let` name that the SELECT lists is such a key too, unless its value
reads a relation by `scalar`, `exists` or `in`, which no such `let` takes. On
PostgreSQL and MySQL the expression written again as the key emits only where
the SELECT also lists each field that it reads, and is PIE-B1003
`order_expression_not_admitted` otherwise. Without JOIN inputs or GROUP BY,
`check --project` reports an ORDER BY key that reads an unknown field, also
through a field of a shape (`home.nosuch`), or calls an unknown function
(PIE-S2103), and one written as a bare constant (PIE-S2380), as a single file
does; a SELECT output is a key only as the whole key, so `-total` reads an input
field `total`. It does not type the key yet; a constant that a `let` name binds
is ordered by as a value. Selected project SQL admits the documented project
scalar subset when its physical carrier requirements are established.

### Named inputs and reusable relationship predicates

`from` introduces the base row input. `let buyer = customers` names another
input without joining it; `left join buyer on ...` introduces that row occurrence.
A name that could mean both an input relation and a scalar value is ambiguous,
not resolved by choosing the first declaration. Pure relation naming may precede
or follow FROM; an expression reading a row input must follow that input's
introduction. Scalar LETs remain after JOINs and before the ordinary WHERE tail,
and named windows (`let name = window(...)`, see [Windows](#windows)) take the
same place. Bare `name = expression` cannot rebind a query name. SELECT aliases
name columns, not row inputs, and therefore have no `let`.

In a `relationship` header, consecutive roles of the same shape may share
the annotation. For example, `same_customer(a, b: Order, c: Customer)`
declares the same three roles as `same_customer(a: Order, b: Order, c: Customer)`.
Each role keeps its position and needs a distinct name. The formatter
keeps the grouping you wrote. Each group ends in a shape name, including
the last group. This shorthand applies only to `relationship` declarations.

To bound the expanded AST, all additional copies of shared shape names in
one source may total at most 1,048,576 UTF-8 bytes. In `a, b, c: Order`,
only the copies for `a` and `b` count, ten bytes in total. An excess is
PIE-P1000 at the first role that would exceed the limit.

A relationship is optional: write an ordinary ON predicate for a one-off match,
or give a reusable row predicate shape-typed parameters. This complete example
keeps the active-customer test inside ON, including both LEFT JOINs:

```pietto
shape Order:
    id: Int
    customer_id: Int
    order_key = unique(id)

shape Customer:
    id: Int
    status: Text | None
    region_id: Int | None
    customer_key = unique(id)

shape Region:
    id: Int
    name: Text
    region_key = unique(id)

source orders: Order = postgres.table("shop.orders")

source customers: Customer = postgres.table("shop.customers")

source regions: Region = postgres.table("shop.regions")

relationship ActiveOrderCustomer(order: Order, customer: Customer):
    order.customer_id == customer.id and customer.status == "active"

relationship CustomerRegion(customer: Customer, region: Region):
    customer.region_id == region.id

query order_customers:
    from orders
    let buyer = customers
    left join buyer on ActiveOrderCustomer(orders, buyer)
    let region = regions
    left join region on CustomerRegion(buyer, region)
    select:
        order_id = orders.id
        customer_id = buyer.id
        region_name = region.name
```

`buyer` and `region` are row aliases; `customer_id` and `region_name` are output
columns. The second ON may read `buyer` because the first JOIN already introduced
it. A missing or inactive customer leaves the buyer fields NULL while preserving
the order. The later LEFT JOIN likewise retains unmatched accumulated rows.
Moving the active test to WHERE would change those rows, so predicate extraction
does not move it there.

A source row binds a parameter by declared shape identity, including the
shape's declaring module; matching field names do not establish the same
shape, so a source of another shape with the same fields is PIE-S2604
(`Relationship R parameter p requires declared shape S; the actual row has
a different shape identity`). A table or query row, in a project also one
imported from another module, binds by its output columns: each field of
the parameter's shape needs a column of the same name and type, compared
after alias expansion on both sides, an enum by its declaration. A column
that may be None does not bind a field of type `T`: neither a column of
type `T | None` nor one of unknown nullability, such as a computed `x + 1`,
as for a def parameter (write `coalesce(x + 1, 0)`, or declare the field
`T | None`). A column of unknown type, such as `None` written alone, is
compared by name only, as a def argument is. Decimal precision and scale are
not compared; extra columns are ignored. The first field, in the shape's
order, that does not match is PIE-S2604 at the argument:
`Unavailable row argument for relationship R parameter p: no column f`,
`...: column f is Text, field f is Int`,
`...: column f is Int | None, field f is Int`,
`...: column f is Int of unknown nullability, field f is Int` or, for enums
of two modules with one name,
`...: column f is Tier from "other.pietto", field f is Tier from "types.pietto"`.
A query that selects a source's columns therefore binds where the source
itself does not. In a project, the rows of a query that has a JOIN of its
own bind a parameter only as the FROM row of a query without JOIN: in a
query with a JOIN, or through `any(...)`, their columns are not known where
the call is bound, so the call is PIE-S2604 with no reason, also when a
column does not match; write the test out, as in `on q.id == x.id`. A
single file proves a key of a query's rows only from its GROUP BY keys, and
a project uses the keys that `check` derives for the query
([Aggregates and grouping](#aggregates-and-grouping)): the parameter
shape's `unique` says nothing about a table or query.
Each call binds its actual row occurrences independently, even when several
rows share a source, table, query or shape. Current JOIN null-extension
remains authoritative over a shape's original non-null fields, for source,
table and query rows alike. Calls are available in ON, WHERE and SELECT and may
be combined with the admitted Boolean operators. The body is one expression,
on the header line after ':' or alone in its block, as a `def` body is. It may
contain literal filters, comparisons and AND/OR/NOT; it reads only its supplied
rows. Aggregates,
windows, ANY and other relation reads are not available inside a relationship
body. A scalar `def` remains the separate mechanism for reusable scalar inputs.
Callable collisions retain their existing namespaces and report ambiguity.
In a project, a relationship one module exports is called in another that
imports it (see [Modules and relationships](#modules-and-relationships)).

A relationship can call another relationship with its own row parameters.
For example, `same_customer(a, b)` can be part of a second predicate that
keeps each pair of orders in just one direction.

```pietto
shape Order:
    id: Int
    customer_id: Int

relationship same_customer(a: Order, b: Order):
    a.customer_id == b.customer_id

relationship customer_pair(a: Order, b: Order):
    same_customer(a, b) and a.id < b.id
```

Calls can forward the same role twice, swap roles, or use a subset. Each
argument must name a parameter of the calling relationship whose shape
resolves to the same declaration as the corresponding inner parameter.
Forward references within a module are allowed. An imported relationship
keeps the names visible in its declaring module, including its own imports.
The query binds the outer roles once. Each inner call expands at its
written position, with the same null-extension and key-proof rules as the
expanded condition. A scalar `def` with the same name still accepts scalar
arguments such as `a.id`.

Composition rejects cycles and limits both the call chain and the expanded
body to 64 levels. Each composed body may have at most 1,000 nodes.
Across the file or explicit-module project the compiler counts composed
bodies and their uses after scalar inlining, charging repeated calls
separately. It allows at most 100,000 nodes and 8 MiB of text, including
row bindings, string literals, field names and scalar argument contracts, counting the
longest row name at each site for each field read. Violations report
PIE-S2604. Existing limits for scalar functions still apply.

There is no public `link` or `relation` binding layer, no inferred FROM, and no
implicit JOIN merely because a relationship is declared. A relationship is not
a foreign key, synchronization rule, database write or promise that a match
exists. Required positive equalities may support a proven upper bound; literal
filters, OR and NOT do not manufacture unconditional equality or coverage.

INNER keeps TRUE matches. LEFT, RIGHT and FULL preserve their respective
unmatched occurrences and NULL-extend the opposite input; RIGHT extends the
whole accumulated left input. CROSS has no ON predicate. There is no `semi
join` or `anti join` (PIE-P1000, with a rewrite suggestion): write
`where any(predicate for row in relation)` or `where not any(...)`, before the
JOIN that should see only the kept rows (see
[Boolean existence with `any`](#boolean-existence-with-any)). FALSE and UNKNOWN
are non-matches.
Inputs, duplicate names, future references and unavailable targets fail closed.
No JOIN kind by itself proves uniqueness, coverage or aggregate fan-out safety.

Selected project SQL retains its existing physical-type limits. An INNER JOIN
narrows in `emit-sql --project` and `compile_query` the fields it narrows in a
single file ([Single-file JOINs](#single-file-joins)): a nullable Bool field
that is a top-level `and` operand of its ON, `field is not None` as such an
operand, and a comparison's field operand there. Each such field is non-null in
the result unless an earlier outer JOIN NULL-extended it or a later RIGHT or
FULL JOIN NULL-extends it, and the emitted ON keeps the test that proves it.
Comparing a Bool field with `True` does not establish a supported Bool
comparison: it can instead report PIE-B1003 `comparison_types_not_admitted`.
These target restrictions are separate from row-predicate and ANY syntax. The
same test in WHERE narrows nothing; moving a condition to WHERE can change
outer-JOIN semantics and is not an automatic rewrite.

### Boolean existence with `any`

`any(predicate for row in relation)` is a `Bool` that is never None. It is True
exactly when at least one row makes the predicate TRUE; FALSE and SQL UNKNOWN
are non-matches. It is False over an empty input. `not any(...)` negates that
result and differs from `any(not predicate for ...)` when no row qualifies or
predicate values are NULL. Literal `None` in a predicate is contextual Bool NULL
and never a match; a known non-Bool body is refused.

`any(...)` takes no `if`: write the test in its body, `any(p and q for o in
r)` (PIE-S2334 ``any takes its test in the body``). `for o in orders` is
every row of `orders` here and in every other generator; in a grouped `sum`
it is refused, never read as the group.

The binder is local to its parentheses. It neither joins an output row nor
reserves that name in the rest of the query. Repeated and nested generators keep
separate row occurrences. The predicate may capture only bindings visible at
that point: ON sees its pre-match prefix and current target, while WHERE/SELECT
see the completed joined row and its actual NULL extension. Scalar LET captures
see only earlier admitted LETs; future, self, an earlier filter's binder and
out-of-scope bindings remain unavailable. Both rows need known fields: an
`any` over a relation of unknown row type, such as a source without a shape,
is PIE-S2334 (`ANY over orders requires known input fields.`), and in a single
file a read of a field of such a FROM row, such as `items.id`, is PIE-S2102
(`Unknown or unavailable field in ANY predicate: items.id`), as is a read of
an output of no type, such as `x = None` of a table the generator reads.

```pietto
shape Order:
    id: Int
    customer_id: Int

shape Customer:
    id: Int
    status: Text | None

source orders: Order = postgres.table("shop.orders")

source customers: Customer = postgres.table("shop.customers")

relationship ActiveOrderCustomer(order: Order, customer: Customer):
    order.customer_id == customer.id and customer.status == "active"

query customer_flags:
    from orders
    let has_active = any(ActiveOrderCustomer(orders, buyer) for buyer in customers)
    where has_active or orders.id == 1
    select:
        order_id = orders.id
        active_customer = has_active
        no_customer = not any(orders.customer_id == buyer.id for buyer in customers)
```

ANY is also usable directly in a scalar LET, ON, SELECT and ordinary tail WHERE
expressions, including OR and admitted scalar wrappers. Its predicate keeps
the existing scalar and type restrictions; this does not add aggregate or window
support to that predicate, or admit Bool aggregate arguments that were
previously refused. The existing whole-relation `exists name` syntax and its
project limits remain separate.

SQL writes the test as `EXISTS (...)`. MySQL 8.4 makes a semijoin of one that
must hold for an ON or a WHERE to hold, and an antijoin of such a
`not any(...)`. Where an outer JOIN NULL-extends the rows, the semijoin loses
the other conditions of the test or repeats rows, and the antijoin can apply to
the JOIN an equality that its test holds, such as `lhs.id = r.id` from
`e.id == r.id and e.id == lhs.id`. MySQL also merges a relation without
grouping, DISTINCT, LIMIT or windows into its reader. MySQL SQL therefore
writes such a test as `EXISTS (...) <> 0`, or `NOT (EXISTS (...) <> 0)`, in the
ON of a LEFT or RIGHT JOIN and in each ON and WHERE whose rows an outer JOIN can
NULL-extend there, but for a relation that ends with the LIMIT of
[Relations of a file on MySQL](#relations-of-a-file-on-mysql). A `value in name` of the same places is written
`(value IN (...)) <> 0`, and a `value not in name` `(value NOT IN (...)) <> 0`.
MySQL evaluates a test in these forms once for each row whose values it reads,
so index the columns that a large subquery compares. Beside the semijoin of a
test that reads no field of the row it tests, such as `any(o.amount > 100 for
o in orders)`, `exists name` or `3 in name`, also over a capturing let that
reads none of its captured fields, MySQL 8.4 loses the conditions of the other
semijoins of that ON or WHERE, so MySQL SQL writes such a positive test in that
form in every ON and WHERE and before a later JOIN, single files included;
MySQL evaluates it once. A `not any(...)` or `not in` has that form too where an
`any(...)`, `exists` or `in` in the plain form must hold beside it, in the
condition of another test or in the `where` of a `let` that captures a row:
MySQL can run such a condition again for each outer row, and then gives wrong
rows for an antijoin beside a semijoin
([why](#mysql-relations-with-an-outer-join-and-another-join)). Project SQL for MySQL also writes in that form, in a WHERE, each
`exists`, `in`, `not exists` and `not in` test of a let that reads a captured
field and that MySQL does not merge: one that ends in `limit`, or that selects a
value with a relation read in it. As a semijoin or an antijoin, such a test
reads the rows that the let has for another tested row once a hash join of the
tested rows is larger than `join_buffer_size` (256 KiB by default). A test under `or`
and every other place keep the plain form, and so does every other
`not any(...)` and `not in`.

Before a later JOIN, WHERE is restricted to ordered conjunctions of positive
or negative ANY tests:

```pietto
shape Order:
    id: Int
    customer_id: Int

shape Customer:
    id: Int
    status: Text | None

shape Region:
    id: Int

source orders: Order = postgres.table("shop.orders")

source customers: Customer = postgres.table("shop.customers")

source regions: Region = postgres.table("shop.regions")

relationship ActiveOrderCustomer(order: Order, customer: Customer):
    order.customer_id == customer.id and customer.status == "active"

query qualified_orders:
    from orders
    where any(ActiveOrderCustomer(orders, buyer) for buyer in customers)
    let region = regions
    left join region on orders.id == region.id
    select orders.id
```

An indented WHERE block may list several such tests. Each filter runs at its
exact authored JOIN prefix; an ordinary row filter or OR across tests belongs
at the tail instead. Later RIGHT/FULL behavior must not move the filter across
its boundary. Such a filter keeps each accumulated row once when some row
makes its predicate TRUE (`any`) or when none does (`not any`); repeated
matches never multiply rows, and its binder is not visible to later clauses.
A tail WHERE ANY remains a scalar existence value with the same rows. These
filters replace `semi join` and `anti join`. No Python generator object,
runtime function value or general higher-order call is created.

Within the existing project type domain, a JOIN may read a source with fields
typed by an enum or a shape, or by an alias of either, with or without `| None`, and
`check --project` completes it. A project types a field of an enum, or of an
alias of one, as that enum, with or without a JOIN and whatever the JOIN makes
of its nullability: it may be selected (also from the groups), compared, tested
with `is None` or inclusive comparison chains, grouped, ordered, partitioned or ordered in a
window, the value of `lag`, `lead`, `first_value`, `last_value` or `nth_value`,
or matched in a JOIN `on`, and a read is checked as a single file checks it, so
`lower(c.status)` and `coalesce(c.status, "x")` report PIE-S2104,
`c.status in ("active", "gone")` (`gone` is no label) and
`c.status not like "a%"` report PIE-S2105,
`where c.status` reports PIE-S2202 and a `def` parameter it does not fit
reports PIE-S2395. With JOIN inputs a `let` name bound to it and another
output of enum type may be selected, and `count(c.status)` reports PIE-S2314.
Without JOIN inputs a project does not complete every such read yet: an
aggregate of an enum field (PIE-S2314 in a single file), a selected `let` name
bound to an enum value and a computed output of enum type other than a window
value, such as `coalesce(new_status, status)` of two enum fields or a
conditional between them, report PIE-S2333 at the table or query, and a project
check does not type the ungrouped `order by` of a relation without JOIN inputs
that is not `select distinct`, so `order by lower(status)` passes
`check --project` there. A list output whose `None` option the other operands
leave untyped, such as `amount in (2.5, None)` with a `Decimal` field, reports
PIE-S2333 without JOIN inputs (`status in ("active", None)` is typed by its
label), and a window value function over an enum field of a row that also has
a field of another enum of the same name, declared in another module, reports
PIE-S2333 with or without JOIN inputs. A single file keeps an alias of an enum as the
alias, so its messages name the alias and its window value functions refuse it
(PIE-S2104).

A table, query or relation `let` that outputs a field typed by a shape, or by
an alias of one, and completes on its own can be the relation of an `any(...)`
or `not any(...)` test, in a WHERE before a later JOIN or at the tail. JOINs
may read it when it has a GROUP BY
but no ORDER BY, LIMIT or window function, when it is a set operation, or when
it is a table or query that only selects, renames, filters, orders or limits
the fields of such a source, directly or through other tables or queries that
do only that. In other cases, for example a relation `let` with no GROUP BY or
set operation, or a table or query with a `let` clause or a computed SELECT
output such as `v = id + 1`, those JOINs may report PIE-S2333 at the table or
query, even when the field is never read. After the JOIN, a `where` test, a
`let` value, a SELECT output or an ORDER BY key reads such a field as that
shape where an operator or a function refuses a shape, as a single file does:
`c.home + 1`, `lower(c.home)`, `c.home like "a%"`, `1 <= c.home <= 2`,
`c.home in (1, 2)` or `c.home == 1` reports PIE-S2105 or PIE-S2104 at the
expression. Otherwise
scalar typing reads such a
field as of unknown type, so a `where` test, a SELECT output, a `let` value or
an ORDER BY key may read it only inside an expression whose own type stays
known: a comparison (`==`, `!=`, `<`, `<=`, `>`, `>=`) with another shape
value, `is None`, `is not None`, and `and`, `or` and `not` over such tests,
for example `c.home is None or c.id > 0`. Any other read there is not
supported yet and reports PIE-S2333 at the table or query: the field itself
(selected, also through a `let` name, or used as an ORDER BY key) and an `in`
or `not in` test of it among other shape values, in `where` too. Without JOIN
inputs a SELECT item that tests the field directly, as `b = home is None` and
`b = home == work` do, also reports PIE-S2333, while `b = h is None` for
`let h = home` is typed; in a `select distinct` relation or one with a
Collect read, any SELECT item that reads the field and a `let` bound to it,
even if unread, report PIE-S2333 too. GROUP BY may name
the field, but selecting it from the groups reports PIE-S2333 as well. An
aggregate of it reports PIE-S2315 at the call, and a window partitioned or
ordered by it reports PIE-S2103 (`window partition field type must be
concrete` or `window order field type must be concrete`); a JOIN `on` that
reads such a field reports PIE-S2334 and PIE-S2335. Shape-valued JOIN operands
remain outside the supported condition domain. Project SQL emission has no
representation for enum or shape fields: with or without a JOIN,
`emit-sql --project` reports a table or query that passes `check --project` and
reads a source declaring one BLOCKED with PIE-B1003 (for example
`field_storage_not_admitted` at the field), or with PIE-B1003
`order_by_evidence_missing` for an ORDER BY key that reads a shape-typed field
inside an expression, such as `home is None`.

Without JOIN inputs, the value of a selected `lag`, `lead`, `first_value`,
`last_value` or `nth_value` of a project table or query, and a `lag`/`lead`
default, may be a field typed by a shape, or by an alias of one, as in a single
file a field of the shape itself may be, and the call gives a column of that
shape. A later table or query may select such a column or read it as a window
value again, and reads it elsewhere as it reads a field of the shape, so a
computed output such as `coalesce(previous, payload)` reports PIE-S2333 at the
table or query; a `select distinct` table or query reports such a window value
of its own PIE-S2339. A window value function over such a field of a row that
also has a field of another shape of the same name, declared in another
module, reports PIE-S2333. A project window partitioned or ordered by such a
field is still refused (PIE-S2103, or PIE-S2102 for a grouped key), and a
window of a table or query with JOIN inputs, and a window inside `qualify:`,
also refuse such a value (PIE-S2104 `value type must be concrete`). A single
file keeps an alias of a shape as the alias, so its window value functions
refuse it (PIE-S2104).

An alternate complete table/query body retains named set operands:

```pietto PIE-S2334
query combined:
    union all current_orders, archived_orders
```

EXPLICIT_MODULES project check supports `union`, `intersect`, and `except`, each
with explicit `all` or `distinct` and at least two named operands. Omitted
quantifiers and single operands receive PIE-S2341; no quantifier is defaulted.
Empty bodies and conflicting/repeated quantifiers are syntax errors. Authored
order and repeated uses are retained. Flat operands fold left; named nested sets
preserve their own grouping. Set bodies have no SELECT/order/limit tail;
referenced named inputs keep their own completed clauses.

Under [S9-NAME-1](spec/phase64-slice9-set-operations-explicit-all-distinct-output-identity-v1.md),
output labels come from the first authored operand and alignment is positional.
Output identities belong to the set, with ordinary local result roles and exact
operand provenance. Every operand must be concrete with the same width and exact
canonical types, including independently validated identical Decimal precision
and scale. An unavailable first operand has no first-available fallback; runtime
emptiness does not change labels. Unknown types never match themselves.

For one row-equivalence class with left/right counts m/n, UNION ALL gives m+n,
INTERSECT ALL min(m,n), and EXCEPT ALL max(m-n,0). Their DISTINCT counterparts
give one exactly when either side, both sides, or only the left side is present.
NULL is equivalent to NULL, and Float rows compare by Float equality
(`-0.0 == 0.0`; see [Float values](#float-values)). Only UNION ALL needs no
row equivalence, allowing matching concrete Any/Bytes/Json types. The other
five forms reject these types. Project emission admits every Float set form on
PostgreSQL and MySQL, a window `percent_rank` or `cume_dist` result included.
[On MySQL](#mysql-float-sets) such a set, but for UNION ALL, is written as
groups. MySQL 8.4 keeps the rows that an INTERSECT or EXCEPT removes in the
table of the set, where a second reader or an index lookup finds them, and
stores a NULL as `0` or `''` where the column is non-null in another operand.
So a MySQL relation that is such a set copies it, in a CTE that ends with
`LIMIT 18446744073709551615`, MySQL's largest, and a column that is not proven
non-null is written `IF(TRUE, x, NULL)` in every operand. MySQL does not push
a reader's filter into that copy, so a `where id == 77` on such a relation of
300,000 rows took 0.5 s where it took under a millisecond before. Pietto
refuses a chain of more than about 30 such relations that each read the one
before with PIE-B1007 `select_nesting_limit_exceeded`,
where about 60 compiled before and the release then sent SQL that MySQL refused
with error 1473 past that depth. MySQL's hash table for sets can also lose
copies of a row in INTERSECT ALL and EXCEPT ALL once the set outgrows
`set_operations_buffer_size`, 256 KiB by default. Pietto's statement
[turns that table off](#mysql-set-memory), but the body of a view made from it
[loses the switch](#mysqls-optimizer-switches). So MySQL SQL numbers the
copies of each row in each operand with `ROW_NUMBER() OVER (PARTITION BY`
every column`)`, compares the numbered rows with INTERSECT DISTINCT or EXCEPT
DISTINCT, and reads the set from a derived table, a final one too. The numbers
cost a sort of each operand, with a Float column too. That sort can fail with
error 1038 once the texts of one row together take more than a fifteenth of
`sort_buffer_size`: about 17 KB at the default of 256 KiB, as 8,000 characters of
three bytes do. It fails for some numbers of rows and not for others, so raise the
variable for such rows. An INTERSECT or EXCEPT over a text that can pass 16,383
characters is refused on MySQL with PIE-B1003 `set_text_width_limit_exceeded`:
MySQL ended one with error 1037 where its rows just filled that hash table, and
such a text has not been measured without it yet.
UNION takes such a text beside another one, a
`TEXT` column of any length or a text literal. Every set operation refuses it
beside a text that MySQL stores as a `VARCHAR`, which is a `VARCHAR` or `CHAR`
column or a computed text of at most 16,383 characters, with PIE-B1002
`set_column_storage_mismatch`.
`except all a, b, c` takes away the copies in `b` and in `c` together, so there
one number runs through the UNION ALL of `b` and `c`. An index lookup in
MySQL's table of a UNION DISTINCT finds no NULL, so a MySQL relation that is a
`union distinct` and may hold a None is SELECT DISTINCT over the UNION ALL of
its operands; MySQL reads it as fast, but for a JOIN or `in` that reads a large
set, which can take up to twice as long.

<a id="mysql-set-memory"></a>MySQL 8.4 answers an INTERSECT or EXCEPT from a
hash table, which it writes to files once the set outgrows
`set_operations_buffer_size`. Over texts of very different lengths, such a
statement can fail with error 1037 or lose its connection, by the chance of the
hash values: 48 of 6,117 statements over sets of 0.3 to 2 MB did, at the default
settings. So a MySQL statement that holds an INTERSECT or EXCEPT, DISTINCT or
ALL, turns `hash_set_operations` off
[for itself](#mysqls-optimizer-switches), and MySQL uses its older temporary
table, with which none of 6,120 failed. While that table fits in
`tmp_table_size`, 16 MiB by default, a statement took 0.1 to 1.2 times as long as
with the hash table. A larger one goes to disk, and then it depends on the row:

- narrow rows with few duplicates, or with any number of them in an `ALL`, whose
  numbered copies are each a row of that table, took 1.4 to 5.3 times as long,
  such as 2.9 s in place of 0.5 s for 400,000 rows of one `Int` on each side;
- 100,000 to 300,000 rows with a text of 200 characters took 1.1 to 1.8 times as
  long;
- a million such rows, and rows with a text of 1,000 characters, took 0.25 to 0.7
  times as long.

A `tmp_table_size` that holds the table, in the session or on the server, avoids
the cost: with 64 MiB those 400,000 rows took as long as with the hash table. A
million rows of one `Int` still went to disk at 64 MiB and did not at 512 MiB.

<a id="mysql-float-sets"></a>MySQL compares `-0.0` and `0.0` as different
values in an INTERSECT or EXCEPT, and can keep them apart in a UNION DISTINCT
beside a wide key. So a MySQL project writes a `union distinct`, `intersect` or
`except` whose rows hold a Float without that operator: it groups the UNION ALL
of the operands by `x + 0e0`, one key for both zeros, and by every other
column. `intersect distinct a, b` over rows `x`, `k` is

```sql
SELECT ANY_VALUE(u2.c0) AS x, u2.c1 AS k
FROM ((SELECT o0.c0 AS c0, o0.c1 AS c1, 1 AS s FROM p0 AS o0)
      UNION ALL
      (SELECT o1.c0 AS c0, o1.c1 AS c1, 2 AS s FROM p1 AS o1)) AS u2
GROUP BY u2.c0 + 0e0, u2.c1
HAVING MIN(u2.s) = 1 AND MAX(u2.s) = 2
```

where `s` says which operand a row comes from. `except distinct` keeps the
groups with `HAVING MAX(s) = 1`, where every operand after the first has
`2 AS s`; `union distinct` has neither `s` nor HAVING. The ALL forms number the
copies of each row with `ROW_NUMBER() OVER (PARTITION BY x + 0e0, k) AS n` and
group by `n` too. A Float column shows the value of some member of its group,
as on PostgreSQL, so a class of `-0.0` and `0.0` can show either. Such a set
needs no copy behind a LIMIT, and a filter on a column that is no Float goes
into each operand. A set whose Float column
[comes from a deviation](#float-values) stays refused, PIE-B1003
`variance_key_not_admitted`.
Project emission keeps an `Int` set column only when its operands have
one physical width, and refuses one whose operands differ with PIE-B1002
`set_column_storage_mismatch`, with one MySQL exception: a
`my_signed_int` operand, a computed signed 64-bit `Int` such as a grouped
`min` or `max` of a `SMALLINT` or `INT` (see
[Aggregates](#aggregates-and-grouping)), an `Int` operation or an integer
literal, also joins `SMALLINT`, `INT` or `BIGINT` operands of one width,
which MySQL types `BIGINT`. The column is then a `my_signed_int` over the
operands' merged range, whatever the operand order. A `row_number`, `rank`,
`dense_rank` or `ntile` result is a `my_bigint` cast to `SIGNED` (see
[Windows](#windows)), so a rank beside such an extreme, such as a
`union all` of `row_number()` and a `min` of an `INT` field, is a
`my_signed_int` too. No other common type is inferred: an `INT` beside a
`BIGINT` or `SMALLINT` column, a rank beside a `SMALLINT` or `INT` column,
and a `my_signed_int` beside two other widths, stay refused. On PostgreSQL
such an extreme keeps the field's width: one of it and a column of that
width is admitted, and one of it and a `bigint` column is refused.
PIE-S2342 covers unavailable inputs/width, PIE-S2343 exact types/Decimal, and
PIE-S2344 required row equivalence. Failed sets keep their original admission
causes; only successful exact owners retire PIE-S2334.

UNION combines nullability conservatively and inherits no branch-local key/FD.
INTERSECT may retain safe subset facts from any operand; EXCEPT uses left value
facts while retaining every right membership dependency. Set alternatives,
quotients and subsets retain separate grain origins. UNKNOWN grain alone is
legal; UNION of GLOBAL inputs does not prove GLOBAL. No source occurrence is
chosen as a representative. Named set outputs compose through replay, either
JOIN role, DISTINCT, nested sets and imports/reexports. A private
single-match request over a set input is proved only by the keys the set
keeps: those of an EXCEPT or INTERSECT whose left input is keyed, and the
no-column key of an EXCEPT of a query by itself; a UNION keeps none.
Private combined IR retains every operand occurrence,
active producer and value/membership map for independent verification and
inspection; legacy IR/SQL/Explain retain their negative boundaries.

EXPLICIT_MODULES project check accepts both ordinary `select:` and
`select distinct:`. DISTINCT compares exactly the final visible selected row,
after grouping/window/QUALIFY and projection, before relation ORDER and LIMIT.
Hidden computations, JOIN intermediates and unselected ORDER inputs are excluded.
NULL is equivalent to NULL here; predicate equality and field nullability do not
change. Each quotient class occurs at most once, without selecting a source-row
representative or inventing ordering, a smaller key, or total cardinality <= 1.

The [Slice-8 support contract](spec/phase64-slice8-row-equivalence-distinct-quotient-grain-origin-v1.md)
requires exact type identity and validated identical Decimal precision/scale;
missing or unpropagated Decimal parameters fail closed. Any, Bytes and Json are
unsupported. Float, resolved Float aliases, finite Float literals and computed,
aggregate and window Float results compare by Float equality: each DISTINCT
class merges `-0.0` with `0.0` and shows one member's value
([Float values](#float-values)). Both targets emit Float DISTINCT, over a
distribution window result too; MySQL writes it as a GROUP BY
([MySQL's `Float` keys](#mysql-float-keys)).
Both targets also support Float `min`, `max` and single-field
`count_distinct` under the same equality law. Other Float
operations retain existing behavior.

DISTINCT preserves canonical output fields and gives non-global results a new
quotient grain domain, including inputs with UNKNOWN grain. Sound GLOBAL or
exact input LIMIT 0/1 posture remains at most one, with authored DISTINCT
retained in the default compile; under `--rewrite-rules v1`, R3 writes a
DISTINCT over a LIMIT 0/1 input as a plain SELECT
([Rewrite rules](#rewrite-rules)). Its own later LIMIT
still limits the quotient result. Relation ORDER
must be determined by visible selected values or existing exact strict FD
proof; PIE-S2340 rejects a hidden representative. Unsupported visible-field
equivalence emits PIE-S2339 ERROR in all check modes, with no successful quotient.

Named DISTINCT outputs compose through imports/reexports, replay and supported
JOIN inputs, across packages in a package-root project too. Single-file/LEGACY_FLAT
and old IR/SQL keep their existing availability boundaries. Private combined DISTINCT IR
retains the exact visible comparison, quotient origin and ORDER/type proofs
for independent verification and inspection, and project SQL emission
(`emit-sql --project`) emits it as `SELECT DISTINCT` in the default compile;
under `--rewrite-rules v1` it emits a plain `SELECT` where R3's premises hold
([Rewrite rules](#rewrite-rules)).

Single-match semantic checking is available through explicit private requests on
completed EXPLICIT_MODULES roots. Ordinary authored compilation supplies no
requests; no marker, keyword, CLI flag or JSON field is introduced. A request
counts actual predicate-TRUE right BAG matches per exact left occurrence at one
explicit JOIN boundary. Equal payloads and the rows an `any` filter keeps do
not change this unit. Mandatory positive equalities in that JOIN's ON, written
by hand or in the body of a relationship-predicate call, may establish equality
to the actual right input's unique key.
The exact completed right producer's LIMIT 0/1 and supported real GLOBAL
aggregate/replay roots may also prove the request. A multi-table JOIN has a
separate boundary and request for each step; it does not create an implicit
whole-path proof. Grain, post-JOIN LIMIT/WHERE, a left input's key or estimates
alone do not prove it.
Legal unproved requests retain a private enforcement obligation and emit
PIE-S2337 WARNING in all three modes; invalid requests emit PIE-S2338 ERROR.
Proved requests emit neither. Successful checks include the exact warning in
existing text/JSON diagnostics. Combined Project IR retains every valid request,
its exact JOIN boundary, input pair and proof roots. LEGAL_UNPROVED
may have correctly VERIFIED IR while still requiring downstream enforcement;
INVALID keeps its owner non-concrete. No execution or data repair occurs.

The [private combined IR boundary](spec/phase64-slice10-project-ir-composition-verification-invalidation-inspection-pure-boundary-v1.md)
uses explicit active outputs and existing occurrence/allocation domains.
Inspection requires an exact VERIFIED analysis bundle. Its Phase64 format is
`pietto.phase64-flat-relational-ir-inspection.v1`; unchanged historical inputs
retain their prior formats and bytes. The standard-library pure evaluator
checks closed document-local structure and evidence links, returning a
normalized rejection without bytes for malformed inputs. External JOIN inputs
must retain their producer; internal accumulated inputs must link to the
actual same-owner preceding JOIN output. Pure OK proves document consistency,
not database semantics, single-match fulfillment or execution capability.
Changed semantic roots require rebuilding the overlay and fresh verification.

Single-file JOIN lowering and selected project JOIN lowering consume checked
input occurrences and conditions. Project SQL still requires its explicit
emission contract and verified physical representations; successful parsing or
semantic completion does not substitute for those target premises. Single-file
`explain` keeps its one-input metadata boundary and reports PIE-I1000 at each
JOIN relation.

### Single-file JOINs

Single-file `check` and PostgreSQL and MySQL `emit-sql` accept INNER, LEFT,
RIGHT, FULL and CROSS JOINs, and `any` or `not any` filters before a later JOIN,
over sources, tables and queries of the same file whose row fields are known.
SQLite `emit-sql` writes these JOINs [between sources](#sqlite-single-files),
without such filters. Name each JOIN input with `let`, then join it by that
name: `let customer = customers` followed by
`inner join customer on ...`. Each JOIN introduces a
distinct input occurrence, even when it reads the same relation as another
input, as `let peer = customers` does beside `from customers`. The FROM
input's name is the name written after `from`: a relation's own name, or a
`let` that names the relation, so after `let base = rows` and `from base` the
query reads `base.id`, not `rows.id`. A JOIN may not take the FROM input's name
(`JOIN binding cannot have the FROM input's name: <name>`) or join one name a
second time (`Duplicate JOIN binding name: <name>`), both PIE-S2335 at the
name; a second `let` of one name is PIE-S2604 (`Duplicate query local name`).
A JOIN on more than equalities can lose rows on MySQL 8.4.12 and 8.4.13 unless its
SQL turns off [a switch of MySQL's](#mysql-index-intersections), which Pietto does.

An EXPLICIT_MODULES project names the FROM input the same way: after
`let c = customers` and `from c` it reads `c.id`, and refuses `customers.id`
as it refuses any name that is no input. At the read it reports what a
single file reports, such as PIE-S2102 `Unknown field: customers.id`,
with three differences: a QUALIFY predicate that reads it outside a window
reports PIE-S2332 `Unknown QUALIFY reference: customers.id`, as for any
unknown name there; after a JOIN a single file also says that `customers`
names a relation, not a binding, and a project does not yet; and a
project can list a SELECT item's diagnostic before a WHERE test's or a
GROUP BY key's, where a single file follows the source order. 0.1.6
projects accepted `customers.id` in a query without a JOIN, outside
`any(...)`, in every clause but HAVING and the ORDER BY of a grouped query;
write `c.id` there. A project HAVING or grouped ORDER BY reads no qualified
input field, with or without an alias: it reports PIE-S2327 or PIE-S2321 as
a single file does.

Every JOIN but CROSS has an `on` predicate: a declared relationship never joins
by itself, and a JOIN without `on` is PIE-S2335
(``JOIN c: write `on` with the condition that matches orders to customers``).
CROSS takes no `on` (PIE-S2336). An `on` is an ordinary row predicate: field
comparisons, calls of [relationship predicates](#named-inputs-and-reusable-relationship-predicates)
such as `on OrderCustomer(orders, customer)`, and their `and`, `or` and `not`
combinations. A relationship call takes, for each parameter, an input that
reads a source of that parameter's shape, or a table or query whose columns
match the shape's fields by name and type (see
[Named inputs and reusable relationship predicates](#named-inputs-and-reusable-relationship-predicates));
its SQL is the SQL of its body written in `on`. A name that is no input the
call can read is PIE-S2604 `Unavailable row argument for relationship
<name> parameter <role>`.

```pietto
shape Order:
    id: Int
    customer_id: Int

shape Customer:
    id: Int
    region_id: Int

source orders: Order = postgres.table("shop.orders")

source customers: Customer = postgres.table("shop.customers")

relationship order_customer(order: Order, customer: Customer): order.customer_id == customer.id

query active_customers:
    from customers
    where customers.region_id > 0
    select id, region_id

query result:
    from orders
    let buyer = active_customers
    left join buyer on order_customer(orders, buyer)
    select order_id = orders.id, region_id = buyer.region_id
```

`buyer.region_id` is None for an order without an active customer, although
`Customer.region_id` is not `Int | None`: the LEFT JOIN decides.

An unshaped source, including one reached through other relations, is refused
with PIE-S2334 at the JOIN that introduces it (the first JOIN for an unknown
FROM row). A JOIN cycle is PIE-S2302 at the closing read, and output schemas
propagate through both FROM and JOIN dependencies. A JOIN of a table or query
of the same file defines it as a CTE of the reader's SQL (see
[Single files and projects](#single-files-and-projects)).

Use `name.field` for a qualified field, or a bare field name when exactly one
visible input has it. Ambiguity is PIE-S2335 and lists qualified alternatives
in input order (`Ambiguous field: id; write orders.id or c.id`). An unknown
field is PIE-S2102. A relation's name is not an input name: after `let c =
customers`, a read of `customers.name` after the JOINs reports
`Unknown field: customers.name; customers names a relation, not a binding:
write c.name`. Value `let` names, inlined `def` arguments, WHERE, SELECT,
GROUP BY and ungrouped ORDER BY use this row scope. Value lets follow FROM and
every JOIN and precede the WHERE after the last JOIN: one before a JOIN is
PIE-S2604 (`A row-value let must follow FROM and every JOIN and precede
WHERE`), except that a `let` that a later JOIN reads as its input names a
relation, as `from` does, so a name there that is no relation, such as one the
module does not import, is PIE-S2301 (`Unknown relation: <name>`) at the
value, and one after that WHERE is the parser's PIE-P1000 for a misplaced
clause (``Clause `let` is out of order or repeated; ...``). A `let` name
cannot equal a visible input field
(`Let binding cannot shadow input field: <name>`) or an input name or its
relation's name (`Let binding cannot shadow input relation: <name>`), both
PIE-S2329. ORDER BY and `having` may read selected outputs by the name rule
after `select` (see [Sources and relations](#sources-and-relations)). Selected
column names remain the authored alias or the field's own name.

A JOIN's `on` sees the inputs before it and its own input, before that JOIN
adds any NULLs. A read of a later input is `JOIN ON reference is forward:
<text>`, a read of a `let` name, a SELECT output or a relation name is
`JOIN ON reference is unknown: <text>`, and a bare field that several visible
inputs have is `JOIN ON reference is ambiguous: <f>; write <alternatives>`,
each PIE-S2335 at the read. An aggregate there is PIE-S2335 (`Aggregate
expressions are unavailable in JOIN ON.`). A non-Bool `on` is PIE-S2202
(`Expected Bool expression in JOIN ON`), and one whose type stays unknown with
no other diagnostic inside it, such as `coalesce(None, None)`, is PIE-S2202
(`JOIN ON expression type is unavailable; the fields it reads need known
types.`), also in the predicate of an `any` filter before a later JOIN.
A condition made only of `None` values, such as `None if orders.id > 1 else
None`, is such an `on`; PostgreSQL emission also refuses a CASE, COALESCE or
NULLIF of only `None` values as a JOIN ON or EXISTS condition, as it does in a
WHERE, since PostgreSQL types it as text (PIE-B1000). Nullable Bool is
allowed: only TRUE matches; FALSE and NULL do not. Operand errors keep their
scalar diagnostic codes.

JOINs operate on the accumulated left row in source order. LEFT makes its
input's fields nullable; RIGHT makes every earlier input nullable; FULL does
both; CROSS adds every pair without changing nullability. An INNER JOIN proves
direct field leaves of the top-level `and` operands of its `on` non-null, also
inside a relationship call: a Bool field, a comparison's field operand, or
`field is not None`. OR gives no such proof. An earlier outer JOIN's
null-extension is retained: a later INNER JOIN never clears it, and WHERE does
not refine it. These types reach output schemas and `def` argument checks
(PIE-S2395).

An `any` filter in a WHERE before a later JOIN keeps each accumulated row once
when some row of its relation makes the predicate TRUE, and a `not any` filter
keeps it once when none does. Equal-valued rows remain distinct and repeated
matches do not multiply them. The binder is visible only inside its own
parentheses, never in the output or a later JOIN (`Unknown field: c.name`,
`JOIN ON reference is unknown: c.id`). A diagnostic inside the parentheses
names the binder as written: `where not any(o for o in orders)` is
`JOIN ON reference is unknown: o`. A filter adds no NULLs and does not
refine the fields it tests.

A WHERE test that compares a LEFT JOIN target's field, tests it with `like`,
an inclusive comparison chain or as the value of an `in`/`not in` list,
directly or through arithmetic, is never True where that JOIN found no match,
so WHERE drops those rows as `inner join` would. In a single file, each LEFT
JOIN target that a top-level `and` conjunct of the WHERE tests this way gets
one PIE-S2383 warning in every check mode, at its first such conjunct. Move
the test into the JOIN's `on` to keep the unmatched rows, or write
`inner join`. An `or`, an `is None` test, a built-in call such as
`coalesce` or an empty `in ()` or
`not in ()` list, which is a constant, is never counted, nor is a target that
a later INNER JOIN's match already reads. A `def` call counts as its body.

In an EXPLICIT_MODULES project the same warning covers a completed table
or query with one ordinary `left join` and no other JOIN. The test must
read a field of that right input, including through a relationship
predicate. A self-join distinguishes the two bindings. The project check
does not trace a row `let` back to a field or cover an `asof` or `unnest`
join. For example, `where o.amount > 100` removes customers with no
matching order. To list every customer with any qualifying orders, put
`o.amount > 100` in the JOIN's `on`. To list only matching orders, write
an `inner join`. The warning itself changes neither SQL nor exit status.
The usual byte limits still count the full document with its diagnostics.

PostgreSQL writes one flat SELECT per relation. Every input is aliased by its
name and every field is qualified. Sources use their `postgres.table` name;
tables and queries use their own name. ON writes the authored `on` with each
relationship call written in place: a single comparison stays bare, as in the
example below, and each operand of `and` and `or` is parenthesized. CROSS has
no ON. An `any` filter becomes a correlated `EXISTS` filter on the
accumulated rows and a `not any` filter a `NOT EXISTS` one. INNER, LEFT and
CROSS JOINs keep pending filters in place; the next RIGHT JOIN adds them to its
ON after its own condition and clears them. Filters still pending at the end
precede the authored WHERE, in JOIN order. GROUP BY, HAVING, ORDER BY and LIMIT
then use the existing tail format.

```pietto
shape Customer:
    id: Int
    name: Text
    region_id: Int | None
    customer_key = unique(id)

shape Order:
    id: Int
    customer_id: Int

shape Region:
    id: Int
    name: Text
    region_key = unique(id)

source customers: Customer = postgres.table("customers")

source orders: Order = postgres.table("orders")

source regions: Region = postgres.table("regions")

relationship CustomerRegion(customer: Customer, region: Region): customer.region_id == region.id

query buyers_by_region:
    from customers
    where any(o.customer_id == customers.id for o in orders)
    let region = regions
    left join region on CustomerRegion(customers, region)
    select customer = customers.name, region_name = region.name
```

PostgreSQL `emit-sql` writes the filter after the JOINs:

```sql
SELECT
    "customers"."name" AS "customer",
    "region"."name" AS "region_name"
FROM "customers" AS "customers"
LEFT JOIN "regions" AS "region" ON "customers"."region_id" = "region"."id"
WHERE EXISTS (SELECT 1 FROM "orders" AS "_pietto_any_1" WHERE "_pietto_any_1"."customer_id" = "customers"."id")
```

MySQL `emit-sql` writes the same FROM and JOIN lines with backticks, and the
same pending filters; it adds `<> 0` to [an existence test of an outer
JOIN](#boolean-existence-with-any). MySQL compares Text under the column's collation, as all
emitted MySQL SQL does. Its 8.4 default, `utf8mb4_0900_ai_ci`, ignores case
and accents, so `'Toronto'`, `'toronto'` and `'tóronto'` are equal there: a
Text equality in `on` or in an `any(...)` predicate may match rows that
PostgreSQL keeps apart, and so give other duplicates and NULL-extended rows.

FULL JOIN requires every condition leaf, after splitting AND, to be
an equality between a field of an earlier input and a field of its own input,
both of builtin Int type after alias expansion; otherwise every target reports
PIE-B1000. A FULL JOIN with a pending `any` or `not any` filter is also
PIE-B1000: a RIGHT JOIN must come between that filter and FULL to consume it.
These refusals are once per relation; other artifacts remain and the command
exits 1.

MySQL has no FULL JOIN. For one inside these limits, MySQL `emit-sql` writes
the inputs through it as a derived table `__pietto_full`, or the first of
`__pietto_full2`, `__pietto_full3`, ... that no relation of the file and no input
or `any` alias of the statement takes in any case: the LEFT JOIN of its condition, then UNION ALL the RIGHT JOIN rows whose first earlier-input
key is NULL. Every key of a matched pair is non-NULL, so those are exactly the
unmatched rows of its own input, and the derived table holds every row and
duplicate a FULL JOIN holds. It carries each field that the rest of the
relation reads as a column `<derived table>_<n>`, and the later JOINs, WHERE,
GROUP BY, windows, QUALIFY, ORDER BY and LIMIT read those columns. Both
branches read each input in one statement, and a table or query of the file
is one CTE, so a CTE that MySQL cannot merge, such as one with grouping or
DISTINCT, would be read twice from one temporary table; each branch reads all its
rows by its name in a SELECT of its own instead
(see [MySQL relations that a statement reads twice](#mysql-relations-that-a-statement-reads-twice)).
A QUALIFY relation's CTE ends with `LIMIT 18446744073709551615` (see
[Single files and projects](#single-files-and-projects)), and so may the
derived table ([Relations of a file on MySQL](#relations-of-a-file-on-mysql)).
A condition that compares a field of one side with one of the other by equality
[coalesces one of them](#mysql-equalities-over-the-rows-of-an-outer-join).
Each later FULL JOIN
writes its derived table, which holds the earlier ones, in both branches, so
the SQL doubles with each FULL JOIN; MySQL emulates at most 8 in one relation
and refuses more (PIE-B1000). MySQL refuses the
relation (PIE-B1000) when a carried field's type is not builtin or is `Any`,
such as an enum, whose column UNION ALL may turn into a string. The emulation assumes, as all
MySQL emission does, that a field of a builtin type reads a column that is
not ENUM or SET.

Selected windows and named windows over known JOIN rows are typed in single
files and both targets emit their resolved JOIN bindings; a hidden QUALIFY
window uses the same facts. ORDER BY after
an aggregate without GROUP BY remains PIE-S2334. Aggregates over JOIN rows
follow the conservative rule in [Aggregates and grouping](#aggregates-and-grouping).
LATERAL capture, set inputs and table functions require a project. A
single-file JOIN cannot use DISTINCT. See also
[typed VALUES and local relations](#typed-values-and-local-relations-in-a-single-file).

### MySQL project FULL JOIN

Use `full join` when both inputs must keep unmatched rows. In a project,
write a direct equality such as `orders.customer_id == customers.id`, or
`same_value(orders.customer_id, customers.id)` to match two NULL keys too.
Each additional condition must also compare a field from each side using
`==` or `same_value`, joined with `and`. Both fields must have the same type and a
supported comparison representation. These include `Int`, `Float`, `Bool`, `Text`,
matching `Decimal(p, s)`, `Date`, `Timestamp`, `UUID` and `Bytes` keys; a `Text`
key of a MySQL `TEXT` column is refused (PIE-B1003 `full_join_not_admitted`).
The usual source, comparison and output checks still apply. A disjunction
or an inequality cannot provide this proof.

The SQL uses a LEFT JOIN followed by UNION ALL with the unmatched part of
a RIGHT JOIN over the same inputs. Where the condition has an `==`, a matched
row must have a non-null left key. The second branch tests that key for NULL, even if the condition names
the right field first; for a key that its relation computes it tests the
column that [the next section](#mysql-project-values-behind-an-outer-join)
describes. Two left rows and three right rows with the same
non-null key yield six rows. A NULL key on each side adds two unmatched
rows. Where each condition is `same_value`, a matched row can have only NULL
keys, so the second branch reads one generated row beside the left input,
``CROSS JOIN (SELECT 1 AS `c0`) AS `m` ``, and tests that value, which is NULL
in an unmatched row alone; a NULL key on each side then matches. Each later JOIN
reads the published columns of the previous stage, and a
later condition that compares a field of one side with one of the other by equality
[coalesces one of them](#mysql-equalities-over-the-rows-of-an-outer-join).
A FULL JOIN reads that stage in both branches, so the SELECTs that MySQL makes of the
SQL double, and a query with an 11th FULL JOIN is
[too large for the server](#statements-too-large-for-the-server).

### MySQL project values behind an outer JOIN

Each field of the side of an outer JOIN that has no row is None. MySQL 8.4
merges a relation without grouping, DISTINCT, LIMIT or windows into its reader
and may then compute a value of that relation, such as `found = 1`,
`coalesce(bonus, 0)` or `bonus is None`, for the missing row too. In a
project, the JOIN therefore writes such a value as
``IF(`m1`.`c0` IS NULL, NULL, `m1`.`c2`)``. The tested column is one that the
relation passes on unchanged and that is NULL only in a missing row: one that
the `on` of a LEFT or RIGHT JOIN compares, or else one that is never None.

A value that is None in each row whose fields are all None needs no such form,
because MySQL computes None for the missing row as well. A LEFT or RIGHT JOIN
writes it as a column, like a field, and a condition such as `where k.margin > 5` over
`margin = price - cost` lets MySQL plan the JOIN as an inner JOIN. Such a value
is, also through earlier relations, a field of the relation and:

- a sign, a `+`, `-`, `*`, `/`, `%`, a comparison or a `like` with such a value on
  one side, and `not` of one;
- an `and` or `or` of two such values;
- `x in (1, 2)` and `1 <= x <= 3`, where `x` is one;
- `a if test else b` of `Int`, `Float`, `Decimal`, `Text` or `Bool`, where `a` and `b`
  both are;
- a conversion to `Float` or `Text` of one, a `nullif` whose first argument is
  one, and a call with one as an argument of `abs`, `sign`, `round`, `lower`,
  `upper`, `trim`, `len`, `substr`, `replace`, `concat`, `lpad`, `contains`,
  `starts_with`, `ends_with`, `matches`, `date_of`, `date_trunc`, `add_months` or
  of a part of a date or a time, such as `year`.

Behind a LEFT or RIGHT JOIN each other value has the IF, and the JOIN stays an outer
one for MySQL whatever a condition on it says; write `inner join` where that is meant.
These are a constant, a parameter, `now()`, a `coalesce`, an `is None`, a `same_value`,
a conditional with one of them as a result or of another type, which MySQL can take for
a `Date` or a `Timestamp` that is never None, a value that reads another relation
(`any`, `in`, `scalar`) or is an `lpad` with a calculated text or width, and in a
LATERAL let a value that reads captured fields alone, and an `in` with no option. So is
a value with a part that is not None for the missing row and has a check or a type that
it can leave, such as the inner sum of `price + (coalesce(fee, 0) + 1)` or the
difference in `price * (100 - coalesce(discount, 0))` over `Int` fields. Pietto does
not look whether such a part can fail for that row; the second cannot. The same holds
for a value that reads a computed value of the captured row. A written value that is a
constant, such as `7`, also keeps MySQL from carrying a condition `id == 7` across the
JOIN.

Where the `on` of an outer JOIN reads such a column, or a field, of a relation that a LEFT
JOIN joined before on the side that can have no row, MySQL makes that LEFT JOIN an inner one
and, without an index on the columns that it compares, a cross product, as in `0.2.7`:
two tables of 2,000 rows took 0.2 seconds, of 20,000 rows 18. An index on them avoids it
where both are fields, but not where one is computed, such as `a * 2`.

Over fields that are never None, MySQL's result metadata calls such a column NOT NULL,
although it is NULL in a row without a partner, as it did in `0.2.7`. The rows, and
those of a `CREATE TABLE ... AS SELECT`, hold the NULL; read the nullability from
Pietto's own `columns`.

In a single file, MySQL takes a `Date` or a `Timestamp` that a `coalesce`, a `max`, a `min`
or a conditional computes from fields that are never None for a value that is never None
itself, as in `0.2.7`. Behind a LEFT or RIGHT JOIN, `r.last <= "2021-01-01"` then also keeps
the rows without a partner. Write `r.last is not None and r.last <= "2021-01-01"`, or use a
project.

A FULL JOIN writes each computed value with the IF. In the SELECT that keeps a row
of its side, MySQL takes a test such as `price * 2 is None` over a column without
None for a constant, and can compute it before it has read a row: now and then such a
statement failed with `BIGINT value is out of range`. The IF costs no time there.

A relation that selects a value with the IF and no column to test ends in
`LIMIT 18446744073709551615`, MySQL's largest, and MySQL then stores all its rows first,
with each value of them, also one that nothing reads. So does one without such a column
that selects a value whose check can fail, such as `amount / quantity`, unless it is a
LATERAL let: a [guard](#filtered-values) above the JOIN could not tell which of its rows
the JOIN misses. So does one of which a LEFT
or RIGHT JOIN reads no field that is never None, where such a guard asks for the filter
of the relation or of one below it: a row that the filter removes, with None in each column
read, would pass for a missing one, and `1000 / coalesce(k.fee, 0)` or
`add_months(k.paid, 1)` would fail for it. A statement with such an `add_months` took 1.6 s
in place of 0.05 s, over 2,000 and 20,000 rows. Select its key as well to avoid that. A
LATERAL let that needs the LIMIT is computed again for each row that it reads, which takes time quadratic in the rows without an
index on the columns that it reads from the outer row. Each output of a grouped,
windowed, DISTINCT or limited relation, of a set operation or of `values` is a stored
column and has neither form.

Pietto cannot tell a MySQL view from a table, so it writes each column of a
source view as a field, and MySQL may compute one that the view computes for
a missing row too. `mysql_rows` therefore refuses a source view with a column
other than a column of what the view reads, a bare literal or an operation
that is NULL when such a column is NULL (PIE-R2007
`view_computed_column_not_admitted`); SQL that you run yourself has no such
check.

### MySQL's optimizer switches

Every MySQL query that Pietto writes, in a project or a single file, and each
key or guard check, sets two optimizer switches for itself, right after its own
`SELECT`:

```sql
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ ...
```

Both are MySQL 8.4's defaults, so at a default session the statement keeps its
plan. They matter only where a session or the server turns one off, as MySQL
8.4.12 then gives wrong rows without an error:

- With `derived_merge=off` MySQL stores every relation, and a statement that
  reads one twice loses rows: 56,431 rows instead of 76,286 on one large set.
  MySQL 8.4.13 gave all of them.
- With `firstmatch=off` it gives wrong rows for a `NOT EXISTS` condition that it
  plans as a semijoin.

The hint does not cover `subquery_to_derived`, which is off by default: with it
on, MySQL 8.4.12 gave wrong rows, or failed with error 1815 or 3973, for some
statements with an `any` or `not any`, a nested `any` with `semijoin=off` beside
it among them. Nor does it cover the variable `optimizer_search_depth`: at 1, where
its default is 62, MySQL repeated rows of a query with a LEFT JOIN and two `any` or
`in` tests over a relation with an INNER JOIN. Leave both at their defaults in a
session that runs Pietto's SQL.

The hint holds for that statement alone, needs no privilege and changes no
session. In a measurement at a default session, 684 of 684 statements kept
their plan, and 1,063 statements took 1.00 to 1.03 times as long with the hint
in the median, 1.07 to 1.16 times at the 90th percentile and 1.84 times at
most. Keep the hint when you run the SQL yourself.

The other switches stay the session's. With `subquery_to_derived=on`, which is off
by default, MySQL 8.4.12 took over a minute for a chain of 15 relations that each
multiply a Float by a `scalar`, and less than a second without it.

A statement with a window that adds DOUBLE values, a `sum` or `avg` of a `Float`
or an `avg` of an `Int`, sets a third variable in the same comment, also when
the window is in a relation that it reads:

```sql
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') SET_VAR(windowing_use_high_precision=ON) */ ...
```

It is MySQL's default too. A session that turns it off moves a sliding frame by
subtracting the rows that leave it, which loses small values beside a large one:
over `1e17, 1.0, 1.0, 1.0, 3.0` the sums of a row and the one before it ended in
`1.0, 1.0, 3.0` instead of `2.0, 2.0, 4.0`.

A statement that holds an INTERSECT or EXCEPT, in its result, a relation that it
reads or a condition, also turns a switch off:

```sql
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on,hash_set_operations=off') */ ...
```

MySQL's default is on, and a session that has it on does not change the
statement. With it on, such a statement can fail with error 1037 or lose its
connection ([what turning it off costs](#mysql-set-memory)). A set of rows with a
Float is [written without either operator](#mysql-float-sets) and needs no such
switch.

<a id="mysql-index-intersections"></a>A statement that MySQL may plan again for
each row, most often a JOIN or an `any` whose condition is more than equalities,
turns another switch off:

```sql
SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on,index_merge_intersection=off') */ ...
```

MySQL's default is on. When MySQL 8.4.12 or 8.4.13 looks a table up for each row
of the relations before it, it can choose the table's indexes anew for each of
those rows. If it then takes the rows that two indexes have in common, and the two hold
every column that the statement reads there, it reads wrong rows from the second
such choice on, most often none. It reports no error. The statement then returns
too few or too many rows. At default settings, with an index on each of `b2`, `b5`
and the primary key `id`, this statement gave 357 rows instead of 12,642:

```sql
SELECT t.id, r.id FROM r RIGHT JOIN t ON r.b2 = 1 AND r.b5 = 2 AND r.id > t.id
```

Pietto turns the switch off where the conditions on some relation, in every `on`,
`where` and `having` of the statement together, include all of these:

- two that can each hold for one value: `==`, `same_value`, `is None`, `in`,
  `like`, or a lower and an upper bound. MySQL rewrites some tests to such ones,
  and they count too: `!=`, `is not None` and a Bool field under a `not`, as in
  `not (r.p or r.a is not None)`, and a bound at the last value of an integer
  type, as in `r.a <= 0` over an `UNSIGNED` column. Every `<=` and `>=` counts, as
  in `r.a <= t.a`, unless a literal of another value stands there, because the
  other side can have such a value. So do `<` and `>` under a `not`. A literal such
  as 2154.5 counts too: beside a `YEAR` column MySQL rounds it to 2155, the last year;
- one that compares it with another relation, an `in` over a query included,
  wherever that `in` stands;
- one that is no equality: an `or`, an `in` list, a bound, `!=`, `like`,
  `is not None`, a Bool field by itself, or a comparison under a `not`.

A test of a calculated value counts as one of a field does, and so do the
tests in a column that a condition reads. An equality that Pietto writes with
bounds counts as these: one [of two types](#mysql-comparisons-of-two-types), and
one of a Float in a statement with an `order by`, a `min` or a `max`
([why](#a-float-equality-that-mysql-answers-from-an-index)). So `r.a == t.a or r.b == t.b`,
`r.a == 1 and r.b == 2 and r.id > t.id` and `not (r.p or r.q) and r.id > t.id`
turn it off, and `r.a == t.a and r.b == t.b` or `r.a == t.a and r.id > 5` do not.
Pietto cannot see your indexes or the types of your columns, so the switch is also
off where MySQL would not have used two indexes, or would have used them rightly.
With it off MySQL reads one index, or the union of two, for each row. Over 200,000
rows most statements that we measured took 1.0 to 1.55 times as long. The cost is
higher where few rows meet both tests and many meet each: a LEFT JOIN of 200 rows
with 30,000 on `r.a == 1 and r.k == "k1" and r.id > t.id` took 2 s in place of
0.06 s, and a statement with two such relations 30 to 90 s in place of 2 s. An
index on both columns together, here `(a, k)`, gives the time back: they took 0.09 s
and 1.9 s with it.

MySQL discards the hint, without a warning, from the body of a view that it
stores. A statement that reads a view made from Pietto's SQL runs under its
session's switches: with one of the first two off it can give the wrong rows
above, and at MySQL's defaults it can fail where the view holds an INTERSECT or
EXCEPT, and give wrong rows where the view's SQL has
`index_merge_intersection=off`. Put the same hint right after the `SELECT` of the
statement that reads the view; it holds for the view's body too. The hint does not
help where that statement compares two columns of the view by equality and the view
holds an outer JOIN: write the comparison as
[the section on such equalities](#mysql-equalities-over-the-rows-of-an-outer-join)
says.

The hint does not cover internal temporary tables in `MEMORY`: a session that
sets `internal_tmp_mem_storage_engine` to it can lose rows of a FULL JOIN over a
relation that MySQL stores. Only an account with `SESSION_VARIABLES_ADMIN` or
`SYSTEM_VARIABLES_ADMIN` can set that variable, also through a hint. The
`mysql_rows` route refuses such a session
([MySQL rows](execution.md#mysql-rows)); SQL that you run yourself has no such
check.

### MySQL's groups over an index

For a `min` or `max` with `group by`, for `select distinct` and for
`count_distinct`, MySQL 8.4 can read one key of each group from an index whose
first columns are the group's, which takes milliseconds on a table of a million
rows. It then tests the conditions on the last key that it read alone. Where they
fail, it leaves the group out, or gives a `min` or `max` of a row that fails them.
At default settings, MySQL 8.4.12 and 8.4.13.1 lose groups of each of these
statements, without an error, once `app.t` has the index beside it:

```sql
SELECT a, MAX(b) FROM app.t WHERE COALESCE(b <= 5, FALSE) GROUP BY a;             -- (a, b)
SELECT a, MAX(b) FROM app.t WHERE c IN (1, 2) AND (c = 1 OR a = 1) GROUP BY a;    -- (a, c, b)
SELECT DISTINCT a FROM app.t WHERE c IN (1, 2) AND (c = 1 OR a = 1);              -- (a, c)
SELECT a, MAX(b) FROM app.t WHERE c IN (1, 2) AND b >= 39 GROUP BY a;             -- (a, c, b)
```

In the last one the key can even be the first of the next group, so that a row shows
a group which has none.

Pietto therefore leaves that plan to MySQL only where each condition of the query,
and of each relation that MySQL merges into it, is one of these:

- a comparison of one column with constants or header parameters, by itself or
  beside others under `and`;
- an `or` whose sides are such comparisons of the same column, or constants. An
  `or` with `is None`, `same_value` or a constant that the type of the column does
  not hold exactly, such as `5.5` for an `Int`, does not count, and neither does a
  list with such a constant;
- a list or an `or` only as the one condition of its column: `c in (1, 2)`, but
  not `c in (1, 2) and c != 2`;
- a list or an `or` on one column only where the column of a `min` or `max` has no
  condition, unless the list is on that column or on a column of the `group by`:
  `c in (1, 2)` for `max(b)`, but not `c in (1, 2) and b >= 39`.

With any other condition, whichever column it reads, the query's `min`, `max` and
`count_distinct` read `COALESCE(b)`, which is `b` but no column of an index, and
its `select distinct a` is written as
`SELECT a ... GROUP BY a HAVING COUNT(*) > 0`, which holds for each group and
makes MySQL read its rows.

A range `low <= b <= high` counts only where the type of `b` holds `low`. A
project knows the storage of the column, also the length of a `Text`: one of
`VARCHAR(4)` does not hold `"cancelled"`. A single file does not know it, so there a
negative number counts as one that it may not hold, as the column can be
`UNSIGNED`; so do a time before 1971 for a `Timestamp`, for a `Float` a number such
as `25.1`, which a `FLOAT` column rounds, and in a list or an `or` each text of more
than one character. `not` of a condition counts as what it becomes:
`not (b > 5 or a == 1)` as `b <= 5 and a != 1`.

A long chain of comparisons counts too. MySQL makes the ranges of each further
comparison under `and` within those that it has, and gives all of them up where
they need more than 8 MiB. It then loses the same groups: 500 times
`b != 1 and b != 2` did so with one index on `(a, b)`, and 64 times with 60 of
them. So 32 such comparisons of one column are too many, and fewer where the
conditions also compare another column with many constants. A list is one
comparison: `b not in (1, 2, 3)` lost no group with 40,000 values.

The rows cost a scan where there are few groups. With 1,000,000 rows in 10 groups,
on both releases, such a `max`, `min`, `select distinct` or `count_distinct` took 0.2
to 0.3 s, where one that keeps the plan took less than 1 ms. With 100,000 groups it
took no longer than the plan did, but for a `count_distinct` under a function of the
group's own column: 0.3 s in place of 0.2 s.

To have the plan back, group by the listed column too, and take the `max` of the
parts:

```pietto
shape Bid:
    item: Int
    kind: Int
    price: Int

source bids: Bid = mysql.table("app.bids")

table parts:
    from bids
    group by:
        item
        kind
    select:
        item
        kind
        best = max(price)

query best_bids:
    from parts
    where kind in (1, 2) and (kind == 1 or item == 7)
    group by:
        item
    select:
        item
        best = max(best)
```

This gives the same rows and took less than 1 ms with 10 items, but up to twice the
time with 100,000. A condition on `price` belongs in `parts`, beside the list of
`kind`. In the same way a `select distinct item` or a `count_distinct(item)` can read
a `select distinct` of `item` and `kind`. A relation that only filters first saves
nothing.

Pietto's SQL counts on that default of 8 MiB. A session that sets
`range_optimizer_max_mem_size` lower can still lose groups: keep 8 MiB or more.

### MySQL relations with an outer JOIN and another JOIN

MySQL 8.4.12 and 8.4.13 can return wrong rows, without an error, where they run
the JOINs of a relation again for each row of the relation that reads it. When the JOINs
hold an outer JOIN, or a `not any(...)` or `not in` filter, which MySQL runs as an
antijoin, and at least one other JOIN, the first row of a run can be the last one
of the run before, so rows are repeated or lost. Here one of two people, of a
team other than 3, came twice:

```pietto
shape Person:
    id: Int
    team: Int

shape Item:
    id: Int

source people: Person = mysql.table("people")

source teams: Item = mysql.table("teams")

source scores: Item = mysql.table("scores")

table scored:
    from teams
    let top = teams
    left join top on teams.id == 3
    inner join scores on teams.id == scores.id
    select id = teams.id, top_id = top.id

query result:
    from people
    let s = scored
    left join s on s.id == people.team
    select id = people.id, top_id = s.top_id
```

On MySQL, `emit-sql` therefore ends such a relation in
`LIMIT 18446744073709551615`, which keeps every row, and MySQL computes the
relation once, before the statement reads it. It does so where one of these reads
the relation:

- an outer JOIN, on a side whose fields it leaves `None`;
- an `any` or `exists` test, or its `not`, that reads a field of the outer row,
  and every `in` and `not in` whose operand reads a field, which MySQL may run
  once per outer row;
- a `let` that captures its row.

The JOINs count as MySQL runs them: with those of each relation that MySQL merges
into the relation, and with a test that an ON or a WHERE requires, such as
`where any(...)`, as a JOIN. A second test inside the `any(...)` that reads the
relation counts too. A `not any(...)` or `not in` that an ON or a WHERE requires
counts as an antijoin, and so needs another JOIN beside it, or an outer JOIN in
what it reads: `where not any(...)` alone, or two of them, keeps the relation's
SQL, and so does an outer JOIN alone. Read by a test inside another test, a
relation with only a `not any(...)` ends in the LIMIT too: the inner test counts
as its other JOIN, although no measured form of it had wrong rows. A relation with an output such as
`known = exists ids`, which reads no column of its row, counts as one that MySQL
merges.

In a single file, the inputs before a `right join` or `full join` stand on such a
side of their own relation. Where their JOINs have that shape, MySQL SQL reads
them from a derived table `__pietto_chain`, or the first of `__pietto_chain2`,
`__pietto_chain3`, ... that no relation of the file and no input or `any` alias
of the statement takes, which ends in the same LIMIT and holds each field that
the rest of the relation reads as a column `<derived table>_<n>`.

A statement can read such a relation more than once
([below](#mysql-relations-that-a-statement-reads-twice)). The form does not depend
on indexes, which Pietto does not know: a primary key on the column of the inner
JOIN prevented the wrong rows in all measurements, but another index did not.

### MySQL JOINs beside a LATERAL table

MySQL 8.4.12 and 8.4.13 can return wrong rows, without an error, where a
statement JOINs tables beside a LATERAL table that they do not merge, which is
each one whose SQL ends in a `LIMIT`:

- a joined `let` with `capture` lines and a `limit`;
- a joined `let` with `capture` lines and no limit that Pietto ends in
  `LIMIT 18446744073709551615`: one where a selected value reads both a field and
  another relation, such as `known = customer_id in known_ids`, or is an `lpad`
  with a calculated text or width ([in full](#relation-blocks-in-projects)), and
  one that a `left join` reads where it selects a captured field or a computed
  value that is not `None` without a row, and neither a field of its own table that
  is never `None` nor one that the `on` compares
  ([which values are](#mysql-project-values-behind-an-outer-join));
- an `asof` JOIN of a single file.

MySQL computes such a table for one row and keeps its rows until it reads the
next one. A JOIN for which it uses no index holds the columns that it needs of
one side in memory. When they outgrow `join_buffer_size`, 256 KiB by default,
MySQL writes the rows to disk and returns them in another order, without
computing the LATERAL table again. MySQL adds bytes of its own to each row there,
so few columns are no protection: with two integer columns, about 100 KB of
values, the rows were right with 5,500 rows in each table and wrong with 6,000.
Here each order gets the two lowest offers for the kind of its part. With 40,000
orders and as many parts, MySQL returned 76,538 rows instead of 53,270, and
with 6,000 of each still 7,919 instead of 7,993:

```pietto PIE-S2345 PIE-S2351
shape Order:
    id: Int
    part_id: Int

shape Part:
    id: Int
    kind: Int

shape Offer:
    kind: Int
    price: Int

source orders: Order = mysql.table("orders")

source parts: Part = mysql.table("parts")

source offers: Offer = mysql.table("offers")

query order_offers:
    let lowest:
        capture parts
        from offers
        where offers.kind == parts.kind
        select price
        order by price
        limit 2
    from orders
    inner join parts on parts.id == orders.part_id
    let l = lowest
    left join l on True
    select id = orders.id, price = l.price
```

On MySQL, `emit-sql` therefore ends the relation that holds the other JOIN in
`HAVING TRUE`. MySQL merges no relation with a HAVING, so it stores the rows of
that JOIN, with a later condition applied to them, and computes the LATERAL table
for one stored row after the other. Where the LATERAL table comes first, its
relation ends in `HAVING TRUE` and the later JOIN reads its rows. A relation with
an `order by`, which no HAVING can follow, ends in `LIMIT 18446744073709551615`
instead. These count as another JOIN, in the relation itself or in one that MySQL
merges with it:

- an `inner join` or `cross join`, also one inside another relation;
- an `any`, `exists` or `in` that a WHERE or an ON requires;
- a `left join` or `right join` of which a later condition drops the rows without
  a partner, such as `where parts.kind > 5`, as MySQL makes an inner JOIN of it.
  Where it comes before the LATERAL table, the relation up to the last such JOIN
  ends in `LIMIT 18446744073709551615`, which keeps the condition out of it.

Any other outer JOIN beside the table is right and keeps its SQL, and so does a
`not any(...)` or `not in`. In a single file the inputs before the JOIN stand in
a derived table `__pietto_chain`, named as in the section above.

All of this holds in a view made from the SQL as long as the view is read alone.
A query that JOINs the view, or reads it in an `any`, `exists` or `in`, brings
another JOIN beside a LATERAL table of the view's own last SELECT, also beside one
with only Pietto's own LIMIT, and Pietto cannot tell a view from a table. End the
SQL of such a view in `HAVING TRUE`, or, where it ends in an `ORDER BY`, in
`LIMIT 18446744073709551615`; without it, a JOIN of such a view over 40,000 rows
with a table of 10,000 returned 68,238 rows instead of 53,410.

MySQL stores the rows of the other JOIN before it returns the first one. With
100,000 rows in each table, whole results took 0.8 to 2.6 times as long as before
where the earlier SQL was right, and some that had run longer than 8 seconds
without an index took 0.4 to 2.4 seconds. The cost is largest for a query that
needs few rows and could take them from an index: the first ten rows of an `asof`
JOIN went from 8 milliseconds to 0.5 seconds. Such a query is faster when a
relation chooses its rows before the JOINs: put the `where`, or the `order by` and
`limit`, into a table that the query reads.

Without an index, the LIMIT that keeps a `left join` apart from a condition on it can
cost far more, as MySQL made an inner JOIN of that `left join` before. With 2,000
rows in each table and `where j.k > 2` over `left join j`, a query went from 0.02 to
5 seconds where the joined relation holds an `any`, and from 9 seconds to more than
60 where it holds a JOIN as well. Write `inner join j` there, which returns the same
rows, as the condition drops those without a partner: each of these queries then
took 0.03 seconds or less, and so did each with an index.

A statement that reads such a relation more than once reads a copy of its SQL
for each read; MySQL computed it for each read before too. The copies stop where one
would do harm: with more than 61 reads, also where they stand in the parts of a
`union all`, and for a relation whose own SQL holds a parameter, which a copy would
repeat, a `limit`, or a window that picks among tied rows, each read takes the relation
[by its name](#mysql-relations-that-a-statement-reads-twice), as it takes one that
MySQL stores anyway, such as one with a test in its `select`.

### MySQL equalities over the rows of an outer JOIN

MySQL 8.4.12 and 8.4.13 can lose a condition of an outer JOIN, and return rows that the JOIN
does not hold, without an error, where a reader compares two columns of the
relation by equality: one of the side whose row may be missing, and one from
outside that side. This query asks for the tickets of each team's lead, once for
each member whom the lead mentors, and MySQL returned the tickets of every mentor:

```pietto
shape Team:
    id: Int
    lead: Int

shape Person:
    id: Int
    team: Int
    mentor: Int

shape Ticket:
    id: Int
    person: Int

source teams: Team = mysql.table("teams")

source people: Person = mysql.table("people")

source tickets: Ticket = mysql.table("tickets")

query result:
    from teams
    inner join people on teams.id == people.team
    full join tickets on teams.lead == tickets.person
    where people.mentor == tickets.person
    select team = teams.id, ticket = tickets.id
```

MySQL moves the WHERE into the SELECTs of the FULL JOIN after it has decided
that the outer JOIN there stays one. It then takes `mentor` and `person` for one
column in the ON as well, and the hash JOIN tests one against the other and
`lead` never. On MySQL, `emit-sql` therefore writes the column of the side whose
row may be missing as `COALESCE(x)`, in a single file as `COALESCE(x, x)`, which
is its value: `mentor = COALESCE(person)`. MySQL still moves that condition and
those beside it into the relation, but no longer takes the two for one column.

It does so for `==` and for `in` with one option, and for `!=` and `not in` with
one option under a `not`, also within `and`, `or` and `not`, in a WHERE, an ON, a
QUALIFY, an `any(...)` or the HAVING of a project, where both operands are columns
that MySQL reads from one relation which it stores and into which it moves
conditions:

- a FULL JOIN, a `union`, or an `intersect` or `except` with a Float column;
- a `select distinct` or an output with an `any`;
- a relation with grouping, where both are keys of the group;
- a relation with windows, where both are in a `partition by`;
- a relation that ends in `HAVING TRUE` [beside a LATERAL
  table](#mysql-joins-beside-a-lateral-table).

A column counts through each relation that hands it on unchanged, and so does an
outer JOIN in what the stored relation reads. A relation with a `limit` takes no
condition of its reader, and neither does another `intersect` or `except`, nor a
relation that a project
[reads more than once](#mysql-relations-that-a-statement-reads-twice), so equalities over it
keep their SQL, as do `same_value`, a comparison with a literal, a parameter or
a computed value, one that has a CAST or ` + 0e0` for its types, other comparisons,
and every condition over inner JOINs alone.
The form does not depend on indexes or on the values of parameters, which Pietto
does not know, so it also stands where MySQL would have read the plain equality
right. Grouped rows that such an equality reads without another condition took
7.0 s in place of 5.1 s, over 500,000 rows; with a condition on a key they took
the same time. In one of several thousand generated programs, with an equality of the two
sides of a RIGHT JOIN whose rows multiply, a statement took more than a minute in place
of 1.3 s.
The statements that `save_recoverable` and `recover` make of a query
have the same form, wherever their own relations need it.

Pietto cannot tell a MySQL view from a table, so it writes `x == y` over two
columns of one source as it stands. Where that source is a view that holds a FULL
JOIN, or another outer JOIN under a `UNION`, a `GROUP BY`, a `DISTINCT` or a window,
as a view made from Pietto's SQL may, MySQL returns the same wrong rows to every
client that compares the two columns. Write the comparison over such a view as
`mentor == coalesce(person, person)`, with the column of the side whose row may be
missing in the call.

### MySQL relations that a statement reads twice

With the [switches](#mysqls-optimizer-switches) that a statement pins, MySQL 8.4
merges a relation into each of its readers, but it stores a relation with
grouping, DISTINCT, a limit or windows, a set operation, `values` or an output
with an `any` that reads, or stands beside, a column of its row that is not a
constant in one temporary table for the whole statement. Once that table leaves
memory, as it does when it outgrows `tmp_table_size` or with `big_tables` on,
MySQL 8.4.12 loses rows of a second read of it or fails with error 1146. MySQL
8.4.13 keeps the rows but can still fail with that error: it did with a
`tmp_table_size` of up to 9 KiB, and at any size while other sessions held the
server's `temptable_max_ram`. Pietto writes the same SQL for both. A
project writes a FULL JOIN as a set operation of its own
([MySQL project FULL JOIN](#mysql-project-full-join)) and the windows of a
relation with a `sum` window of an `Int` in a derived table that MySQL computes
for each read, while a relation whose only windows are `Float` totals or other
functions counts as stored, as does every relation with an `any(...)` or another
subquery in an output, over a source or a relation, or with an `lpad` of a
calculated text or width ([Expressions](#expressions)). A single file writes a
FULL JOIN as a derived table inside the SQL of its relation, which MySQL
merges unless it has one of the forms above; to MySQL
no column of that derived table is a constant, also one that holds a constant
([Relations of a file on MySQL](#relations-of-a-file-on-mysql)).

On MySQL, a statement that reads a stored relation more than once, as both arms of
a FULL JOIN do or a JOIN of a relation with itself, therefore reads it each time by
its name in a SELECT of all its rows, as
``(SELECT * FROM `p4` LIMIT 18446744073709551615) AS `m3` ``. MySQL computes the
relation once, so all reads have the same rows, also of a relation that picks among
tied rows, by a `limit` or a `row_number` window, and a parameter in its SQL stands
there once. The LIMIT, MySQL's largest, keeps the conditions of a reader off the
shared table: with the bare name MySQL 8.4.12 lost rows of the second read once that
table had left memory.

The LIMIT does not prevent error 1146. A statement that reads a stored relation more than
once, by its bare name or in this form, fails with that error when the server has no memory
left for temporary tables: while other sessions hold its `temptable_max_ram`, or with a
`tmp_table_size` of a few KiB. It then returns no rows, never wrong ones, and
[`execute()`](execution.md#errors) reports PIE-R3003 with the detail
`temporary_table_memory_limit_exceeded`. Run it again, raise `temptable_max_ram`, or send
`SET SESSION big_tables = ON` before SQL that you run yourself: with it none of 124
generated programs failed, and they took 2.4 to 2.9 times the time.

In this form 5,148 generated programs with two to nine such reads gave the rows of
PostgreSQL 18.7 on MySQL 8.4.12 and 8.4.13, under twelve settings of the optimizer and
of the memory for temporary tables. Not compared are the 4.5 % of these runs that took
more than four seconds, and up to 13 % of the programs under the setting that turns
merging off, which the test did not reach. Three programs have a `limit` after an
`order by` of a key with NULLs, which MySQL sorts first and PostgreSQL last: they gave
the same rows once PostgreSQL sorted them first too. MySQL copies the stored rows for each read:
two reads that use most of the rows took as long as with the bare name, two that each keep a
few of 50,000 rows up to about three times as long (109 ms for 65 ms, 423 ms for 244 ms),
and four reads of a window over 150,000 rows three times as long, 2.1 s for 0.7 s.

A read through a relation that MySQL merges counts once for each read of that
relation. An operand of an `Int` `/` or `%` under a [guard](#int-division) stands in
it twice, one of a [Float `*` or `/`](#mysql-float-arithmetic-cell) three or four
times, an operand of a guard inside another one more often, and so does what it
reads. A relation of at most one row, an aggregate without `group by` or an empty
`values`, is read by its bare name, and one that stands
[apart from a LATERAL table](#mysql-joins-beside-a-lateral-table) by copies of its
SQL.

MySQL would merge three kinds of relation that pick among tied rows into each read, and
so pick for each: a relation of a project with a `sum` window beside a `row_number`,
`ntile`, `lag`, `lead`, `first_value`, `last_value` or `nth_value` window or a `rows`
frame, one that joins a let with a `limit`, and one whose `where` reads a let with
`capture` lines and a `limit`, by `in`, `not in` or `scalar`. Where a statement reads one more than
once, its SQL ends in `LIMIT 18446744073709551615` too, so that MySQL stores it. MySQL
then computes the relation for all its rows, whatever a reader asks for: a query for a few
rows of 50,000 took 0.9 s in place of 0.5 ms, the time of 0.2.7, whose two reads could pick
different rows.

No rows tie where the `order by` of the let, or the `partition by` and `order by` of the window
together, name every field of a `unique(...)` key of the source, none of which may be None. The
let or the relation with the window reads that source with `from` and joins nothing. Each
read then has the same rows, so the relation keeps its SQL and MySQL looks up only the
rows that a condition keeps. End the `order by` with such a key where rows can tie:

```text
table latest:
    let last_order:
        capture customers
        from orders
        where orders.customer == customers.id
        select id
        order by placed desc, id desc
        limit 1
    from customers
    let o = last_order
    left join o on True
    select customer = customers.id, order_id = o.id
```

`emit-sql` refuses a second read of an `intersect` or `except` whose rows hold no
Float. MySQL keeps such a set in a table that every read shares, and on both releases
a second read lost rows or failed with error 1030, even in memory: PIE-B1003
`relation_read_limit_exceeded`, at the first JOIN that reads the relation with the
relation's declaration as a related location, or at that declaration when no JOIN
reads it. A FULL JOIN reads each of its inputs twice, and a guard its operands.
Read the set in one relation that MySQL stores and read that one in its place, any
number of times, or emit the statement for PostgreSQL. For a set `common`:

```text
table w:
    from common
    select distinct id, key
```

An `intersect all` or `except all` can hold equal rows, which `distinct` would merge.
Over one, select `id`, `key` and `n = row_number() window(order by id)` instead.

### Backward asof JOIN

`asof left join NAME on ...` keeps, for each earlier row, the latest row of
`NAME` whose keys match and whose time is at or before the earlier row's time:
for each order, the price that was valid when it was placed. This is the rule
of pandas `merge_asof` with its defaults (backward, exact matches allowed).
`asof inner join` does the same and drops the earlier rows that find none.

```pietto
shape Order:
    id: Int
    product_id: Int
    ordered_at: Timestamp

shape Price:
    product_id: Int
    valid_from: Timestamp
    amount_cents: Int
    price_key = unique(product_id, valid_from)

source orders: Order = postgres.table("shop.orders")

source prices: Price = postgres.table("shop.prices")

query order_prices:
    from orders
    let price = prices
    asof left join price on orders.product_id == price.product_id and orders.ordered_at >= price.valid_from
    select order_id = orders.id, price_cents = price.amount_cents
```

- **Form.** The `on` is zero or more keys `EARLIER.k == NAME.k`, then one time
  test `EARLIER.t >= NAME.t`, joined with `and`, on one line and without
  parentheses. You may swap the fields of any one test or of several:
  `price.product_id == orders.product_id` is the same key, and
  `price.valid_from <= orders.ordered_at` is the same backward time test.
  The keys keep their written order in the SQL. Both sides of the time test are `Date` or
  both are `Timestamp`, and a key is not a `Float`. A table without keys,
  such as one exchange rate per moment, has only the time test:
  `asof inner join rate on orders.ordered_at >= rate.valid_from`. Another
  spelling of the line, such as `left asof join` or an `on` in parentheses,
  is PIE-P1000, with this form as its hint. Another `on` is PIE-S2336, with
  its rewrite where one exists. A JOIN without `on` is PIE-S2335, and so is
  a field name without its input that both inputs have, as in any JOIN.
- **One latest row.** `NAME` is a `source` whose shape declares a
  `unique(...)` whose fields all lie within the matched key fields and the
  time field: `price_key = unique(product_id, valid_from)` above, or
  `unique(valid_from)` for a rate table without keys. Pietto never picks one
  of several tied rows: without such a unique the JOIN is refused
  (PIE-S2386), and the message names the unique to declare or the key to
  match. A table, a query or a `let NAME:` block is no such input
  (PIE-S2386). The unique is a trusted declaration. A project that also
  aggregates can check it at run time ([Types and shapes](#types-and-shapes)).
  If the check runs, duplicate keys fail the attempt. Without the check, a
  single file returns one of the tied rows and a project returns each of them.
- **None.** A `None` key or time, on either side, matches nothing, so
  `same_value` is no key (PIE-S2336): it would match two `None` keys, which a
  `unique(...)` lets repeat, and so tie several rows. A matched
  row whose other fields are `None` is still a match.
- **Rows.** `asof left join` keeps every earlier row, with the joined fields
  `None` where nothing matches; `asof inner join` drops those rows. Equal
  earlier rows each get their own row, and one joined row may serve many
  earlier rows.
- **After the JOIN.** A `where` test of a joined field tests the chosen row
  and never falls back to an earlier one. After `asof left join` such a test
  also drops the rows without a match and warns (PIE-S2383), as after
  `left join`; to keep them, test the chosen row in `select`:
  `x = price.amount_cents if price.amount_cents > 100 else None`.
- **Aggregates.** The JOIN repeats no earlier row, so in a single file an
  aggregate of earlier fields after it, such as `sum(orders.quantity)`, is
  accepted. An aggregate of a joined field, such as `sum(price.amount_cents)`,
  may count one price for several orders and is refused (PIE-S2381).
- **Limits.** One asof JOIN per query: put the first into its own query and
  `from` it. There is no lower bound or tolerance, no forward or nearest
  direction, no strict `>` and no validity range; each is PIE-S2336, with
  a rewrite where one exists. For a validity range, write a plain `left join price`
  whose `on` has the keys and both tests,
  `orders.ordered_at >= price.valid_from and orders.ordered_at < price.valid_to`.
- **MySQL.** MySQL writes the same SQL with its own quotes: the `LATERAL`
  latest row in a single file, the latest-row test in a project. The
  `asof inner join` of a single file, outside the seven qualified forms below,
  adds a test of the joined time that every row passes, ``NULLIF(`price`.`valid_from`, `price`.`valid_from`) IS NULL``:
  without one MySQL 8.4 applies a later `order by` and `limit` before the JOIN
  drops rows. Another JOIN of the single file is kept apart from the `LATERAL`
  row ([MySQL JOINs beside a LATERAL table](#mysql-joins-beside-a-lateral-table)).
  In a single file a `Text` key compares under the column's
  collation, as in any MySQL JOIN, so the declared unique must hold under it (a
  MySQL `UNIQUE` index on those columns ensures that). A single file refuses
  an asof JOIN in a relation with a FULL JOIN, which MySQL emulates with UNION
  ALL (PIE-B1000), except in a file that is one of seven qualified forms with
  changes limited to names, blank lines, whole-line comments, repeated
  spaces between words on unquoted lines, trailing whitespace, an initial
  byte order mark or CRLF line endings
  ([0.1.12](release-notes-archive.md#an-asof-join-beside-a-full-join-in-seven-mysql-single-files)). Each
  database finds the latest row fastest with an index
  on the joined table's keys and time, such as `(product_id, valid_from)`.
- **Projects.** An explicit-module project checks an asof JOIN with the same
  rules and messages, except that it reports a JOIN without `on` as
  PIE-S2333. It also needs flat fields: no `collect` or `unnest` in that
  query and no nested-relation field in an earlier input (PIE-S2336). It emits the
  JOIN in a table or query
  without a relation `let NAME:` block whose FROM is not a table function;
  elsewhere, such as a query whose earlier input is a `let NAME:`
  block or whose asof JOIN is inside one, the JOIN is checked and then
  refused with PIE-S2336: do the asof JOIN in a table or query without such a
  block first, and read that one with `from`.
  An aggregate after an asof JOIN is accepted only where its `on` keys match
  a `unique(...)` of the joined source, as after any JOIN, and is otherwise
  refused (PIE-S2333): do the asof JOIN in one query and aggregate in a query
  that reads it with `from`.
- `asof` stays an ordinary name everywhere else: `select asof = orders.id` is
  a valid output.

## Change blocks

A `change` names a sequence of SQL statements for review. A file can
contain both a change and a query, as in
[review changes](../examples/queries/review_changes.pietto). The query
still needs an explicit source. A table created by a change does not
become a source, and compiling or running a query never runs a change.

```pietto
shape Ticket:
    id: Int
    closed: Bool

change prepare:
    create table tickets: Ticket
    alter table tickets add column note: Text | None
    alter table tickets rename column note to memo
    insert into tickets:
        id = 1
        closed = False
    update tickets:
        set memo = "Reviewed"
        set closed = True
        where id == 1
    delete from tickets:
        where memo is None
```

Each change has a unique name within its file and 1 to 256 statements.
Check statements in order within that block. A second change cannot
assume the first has run. A table may have one namespace, as in
`app.tickets`. Use a consistent qualification for the same table name.
Physical names start with a lowercase ASCII letter and contain up to 63
lowercase ASCII letters, digits or underscores.

On PostgreSQL, a table whose name starts with `pg_` needs its namespace, as
in `app.pg_notes`. PostgreSQL reads the bare name as a relation of its own
`pg_catalog`, even after the block created such a table, so `emit-change`
refuses it. A database refuses some other names itself: the columns `ctid`,
`xmin`, `xmax`, `cmin`, `cmax` and `tableoid` on PostgreSQL, the columns
`db_row_id`, `db_trx_id`, `db_roll_ptr` and `fts_doc_id` on MySQL, and a
table name that starts with `sqlite_` on SQLite.

- Use a plain shape declared in the same file or put indented column
  declarations under `create table tickets:`. Use `Int`, `Bool` or
  `Text` and add `| None` for a nullable column. A shape with derived
  values, constraints, annotations, keys or indexes cannot define a
  change table. A newly added column must allow NULL. `Text` becomes `TEXT`,
  which holds at most 65,535 bytes on MySQL. Each database limits the columns
  of a table (1,600 on PostgreSQL, 1,017 on MySQL, 2,000 on SQLite), and
  PostgreSQL and MySQL also limit the bytes of a row.
- A column that a change creates or adds compares text by code point, as
  Pietto's `==` does, whatever the default collation of the database or of a
  DuckDB session: `Text` is `TEXT COLLATE "C"` on PostgreSQL and DuckDB and
  `TEXT CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin` on MySQL, and SQLite
  compares text that way already. MySQL and SQLite store a `Bool` as an
  integer, so its column has `CHECK (... IN (0, 1))`. A SQLite table that a
  change creates is `STRICT`, as the
  [`sqlite_file` route](execution.md#sqlite-file-route) and the SQLite
  emission contract require; SQLite accepts `STRICT` from 3.37.0.
- MySQL refuses to rename a column that a CHECK reads (error 3959), so Pietto
  names each MySQL CHECK, and renaming a `Bool` column that the change
  declared drops its CHECK and adds it again in the same `ALTER TABLE`. The
  name is `<table>_chk_<n>`, the form of MySQL's own names, as in
  `tickets_chk_305451189`. It holds the table's name without its namespace,
  and `n` is 100000000 plus the first 7 hexadecimal digits of the SHA-256 of
  the column's name, or the next number that no other column of the table
  holds at that point of the change. When `RENAME TABLE` or `ALTER TABLE`
  renames the table, MySQL puts the new table name into the CHECK's name and
  keeps the number: after `RENAME TABLE tickets TO tickets_2025` the same change can
  create `tickets` again. MySQL refuses to give such a table a name of more
  than 50 characters, since the CHECK's name would pass 64 (error 1059 or
  3507). `CREATE TABLE new LIKE tickets` gives the copy's CHECKs the names
  `new_chk_1`, `new_chk_2` and so on, so it fails for a name of more than 58
  characters, 57 with ten or more `Bool` columns (error 3507).
- In a table whose own name has more than 50 characters, a MySQL CHECK's name
  is instead the column's first 47 characters, `_` and the first 16
  hexadecimal digits of the SHA-256 of the table's name without its namespace,
  a dot and the column's name. It stays when the table is renamed, so creating
  the table again under its old name in the same schema fails (error 3822)
  until the CHECK is dropped. The same error stops a change that adds a `Bool`
  column whose number an earlier change gave to another column of the table,
  as happens to one pair of names in 268,435,456. On MySQL a later change, or a
  statement of your own, that renames a `Bool` column that an earlier change
  declared fails until its CHECK is dropped (`SHOW CREATE TABLE` lists it), and
  a foreign key on the column cannot have `ON UPDATE CASCADE`, `ON UPDATE SET
  NULL` or `ON DELETE SET NULL` (error 3823), as for any column that a CHECK
  reads.
- On MySQL, adding a `Bool` column, and renaming a `Bool` column that the
  change declared, copy the table to check its rows against the CHECK and
  block writes to it until they finish (`ALGORITHM=COPY`, `LOCK=SHARED`).
  MySQL can add a column that has no CHECK without copying the table.
- An insert supplies one row. Set each column once and supply all known
  required columns. Values are signed 64-bit decimal integers without
  separators or leading zeros, `True`, `False`, double-quoted text without
  backslashes or control characters, or `None` for NULL. The text also
  cannot hold the code points that Unicode 16.0 lists as ignorable by
  default, the line and paragraph separators or the interlinear annotation
  marks. A reviewer cannot see them, or they change the order in which
  text is shown: the soft hyphen (U+00AD), U+034F, U+061C, U+115F, U+1160,
  U+17B4, U+17B5, U+180B to U+180F, U+200B to U+200F, U+2028 to U+202E,
  U+2060 to U+206F, U+3164, U+FE00 to U+FE0F, U+FEFF, U+FFA0, U+FFF0 to
  U+FFFB, U+1BCA0 to U+1BCA3, U+1D173 to U+1D17A and U+E0000 to U+E0FFF.
  The message names the first one found. Change text therefore cannot hold
  an emoji that needs U+FE0F, U+200D or tag characters, or text that needs
  U+200C or U+200D, such as Persian. Other characters that look like a
  space are accepted, among them the no-break space (U+00A0) and the
  Braille blank (U+2800).
- An update has one or more `set` lines. An update or delete needs one
  `where` comparing a column to a non-NULL literal with `==`, or testing
  `is None` or `is not None`. Use a column declared earlier in this
  block by `create table` or `add column`, following any rename.
  `is not None` on a required column is refused. A valid predicate can
  still match every row. Text equality is the database's own `=` on that
  column, so it compares code points.
- `drop table tickets` removes the table and its data if executed.
  A dropped table must be recreated before further use in this block.
  A reference to a pre-existing table is an external requirement.
  Its existing columns and constraints are unverified.

`check` validates the file. To inspect one change, run
`pietto emit-change FILE --name prepare --dialect postgres`. For a project,
replace `FILE` with `--project ROOT --module PATH`. The path identifies the
file that declares the change. An error anywhere in the project check
prevents emission. The [JSON report](spec/cli-json-v1.md#emit-change)
lists the ordered statements and the `external_tables` they require.
`--format json` is optional.

**The SQL includes literal values.** Even a successful report can include a
`DROP TABLE` for an external table. The JSON fields `catalog: "not_read"`
and `execution: "not_run"` apply even when `ok` is true.
Review the actual schema, search path, temporary objects, triggers, permissions,
affected rows, locks and transaction behavior with the database owner. The compiler
does not open the database or apply the SQL.

## Recursive relation lets

Use a recursive `let` for a graph walk inside a relation. Choose what
constitutes one output row. In [reachable](../examples/queries/reachable.pietto),
two paths reach vertex 4 and an edge returns to the start. With
`recursive union distinct:`, each reached vertex appears once. The
result is the single column `vertex`. Expansion stops when no new
vertex appears. A depth limit would change this question and is refused.

```pietto
query paths:
    let walk:
        recursive union all limit 2:
            anchor 1
            step 1, 2
            step 1, 3
            step 2, 4
            step 3, 4
    from walk
    select vertex, depth
```

This query returns five rows. The anchor has depth 0, the two intermediate
vertices have depth 1 and both visits to vertex 4 have depth 2. `union all`
requires an inclusive maximum depth. Every matching edge for every incoming
row contributes a row. Duplicate anchors and parallel edges count. Cycles
can grow the result quickly. Write `order by` to request a result order.

Write all `anchor` lines before the `step` lines. A step lists the source
and destination in that order. Literal vertices are signed 64-bit integers
or `None`. An empty `anchor` or `step` line alone denotes no anchors or
no edges, respectively. An anchor of `None` produces one NULL. NULLs
deduplicate together, but a NULL never matches an edge by equality.
The literal result has `vertex: Int | None` and, for `all`, `depth: Int`.
The compiler builds typed VALUES. It accepts up to 4,096 anchors and 4,096
edges per graph, depth 0 through 256, and at most 1,000 expanded rows per
graph and 4,096 per file. Exceeding a limit fails the whole check.

In an explicit-module project an alternative to literal input is one
`anchor seeds.id` and one `step edges.src, edges.dst`. Declare both
sources and their shapes in that file. Use direct `Int` or `Int | None`
fields. Only `union all limit N` with N from 0 through 8 is available
for this form. The compiler generates one layer per depth using joins and
`UNION ALL`, including a checked, empty step at depth zero. A file allows
up to 64 generated auxiliary relations. A table walk uses the larger
of two or N + 1 layers. An empty literal result uses one helper relation.
These layers count towards the existing 64 local relations per declaration
and 16 nested reads. Diagnostics refer back to the written let.
These limits bound compilation. The number of matching rows still
depends on the data. Schema declarations
cannot prove how far distinct reachability must traverse a table. Such a
request fails without guessing a limit.

Literal walks use the usual local relation rules for single-file PostgreSQL
and explicit-module PostgreSQL, MySQL, DuckDB and SQLite projects. Table
walks require the set operations available to the first three project
targets. A project query may group or aggregate directly over the walk. A
query that groups the rows of a JOIN with it is PIE-S2333, as for a VALUES
input: join in one query and group in the next. Ordinary cyclic bindings, arbitrary recursive functions and
mixed table and literal graphs remain outside this syntax.

## Relation blocks and relation references

### Typed VALUES and local relations in a single file

Use `values` for fixed rows and `let name:` to give an intermediate result a
name inside one table or query. The file may have no sources or only
`postgres.table` sources. For example, save this file as `paid.pietto`.

```pietto
query paid_orders:
    let orders:
        values(id: Int, amount: Int | None):
            1, 20
            2, None
            1, 10
    from orders
    where amount > 0
    select id
```

`pietto check paid.pietto` checks the file. `pietto emit-sql paid.pietto
--dialect postgres` writes one statement for `paid_orders`. It defines
`orders` as a local common table expression (CTE). The filter keeps both
rows with `id = 1` and drops the row whose amount is NULL. The query has
no ORDER BY, so it promises no row order.

The body of a top-level table, query or local relation can be a typed
VALUES body. Write just the header, such as `values(id: Int, label: Text | None)`,
without the colon and rows, for an empty relation with those columns.
Each column takes `Bool`, `Int`, `Float` or `Text`, optionally followed by
`| None`. Each row gives one literal per column. A signed number counts
as a literal. An `Int` must fit in signed 64 bits. An integer literal
cannot stand in for a `Float`. A body has at most 64 columns and 1,000 rows.
The generated SQL casts each cell, including NULL, to its declared type.

Put each local relation before the outer `from`. It can also have an
ordinary FROM body, for example to filter a source before a JOIN.
Read a local relation through FROM or JOIN in its declaring table or
query. Other local relations of that declaration can read it, even
before its definition. The usual single-file SELECT rules apply. For
example, `group by id` and `select id, n = count()` can count repeated
rows from a local relation.
Repeated reads share one CTE. Keep the names distinct from one another,
the file's sources and relations, and the declaration's JOIN bindings.
Each local relation must be read. Reads cannot form a cycle. The limits
are 64 local relations per declaration and 16 levels of reads from its
outer body.

A test of a group in a SELECT item, such as `any(o.id > 1 for o in group)`,
reads a local relation as `count()` does. An `any(...)` or `not any(...)`
filter in a declaration with local relations, including its local bodies,
gives PIE-S2334. A separate
declaration without local relations can still use these filters. Mixing
these blocks with `capture`, a set operation, query parameters or other
project-only syntax keeps the original refusals for the whole file.
Single-file `explain`, MySQL and SQLite emission and schema-version-1
projects keep PIE-S2345 for a local relation and PIE-S2347 for a VALUES
body.

### Relation blocks in projects

The parser accepts the following forms. In an EXPLICIT_MODULES project a closed
relation let, a typed VALUES body, a bounded `generate_series` table-function
input, a closed `exists`/`not exists`, `scalar` or `in`/`not in` read, a let
with `capture` lines read by `exists`, `scalar` or `in`/`not in` or joined
LATERAL by `cross join`, `inner join` or `left join` and the header of an
entry query whose own body reads a relation with `from` are
available, as described after the example; every other form is not available
yet:

```pietto PIE-S2346 PIE-S2346 PIE-S2345 PIE-S2345 PIE-S2350 PIE-S2350 PIE-S2348 PIE-S2345 PIE-S2345 PIE-S2351 PIE-S2349 PIE-S2345 PIE-S2347 PIE-S2345 PIE-S2347 PIE-S2352
query vip_report(cutoff: Int, label: Text | None):
    let vip:
        from customers
        where tier == "gold"
        select:
            id
    let big_vip_orders:
        from orders
        where customer_id in vip and total > 1000
        select:
            latest = max(order_day)
    from orders
    where customer_id in vip and order_day >= cutoff
    select:
        id
        latest_day = scalar big_vip_orders.latest
        note = coalesce(label, "none")

query frequent_customers:
    let counts:
        from orders
        group by:
            customer_id
        select:
            customer_id
            n = count()
    from counts
    where n > 10
    select:
        customer_id

query customers_with_recent_orders:
    let recent:
        capture customers
        from orders
        where orders.customer_id == customers.id
        select:
            id
    from customers
    where exists recent
    select:
        id

query all_codes:
    let seed:
        values(id: Int, label: Text | None):
            1, "new"
            2, None
    let codes:
        union all seed, archived_codes
    from codes
    select:
        id

query empty_seed:
    values(id: Int, label: Text | None)

query days:
    from generate_series(1, 31, 1) as n
    select:
        n
```

In an EXPLICIT_MODULES project whose sources have these fields, with
`archived_codes` matching the columns of `seed`, every query above checks as
written; `days` emits and compiles for PostgreSQL only (see below). The full
example also uses forms that single files and LEGACY_FLAT projects refuse.

Only an entry `query` header declares parameters. A relation let, `let NAME:`,
starts a top-level table or query body, before its `from`, set operation or
VALUES body; several lets sit side by side. Lets are one level only: a let body
never contains another `let NAME:`. It may start with `capture` lines, one name
per line, and then holds exactly one FROM-based, set operation or typed VALUES
body. There is no inline `from x:` block: a derived table is a let read with
`from x`, and `from` takes a relation name or a table function such as
`generate_series(1, 31, 1) as n`. Scalar row values use `let name = expression` after the JOINs and before
the ordinary WHERE tail; this is distinct from a relation block. A typed VALUES
body has one row per line; its header without `:` has
zero rows. `in` and `not in` take a relation name, `exists` takes a relation
name, and `scalar` reads exactly `relation.column`. A join right side may name
a let, so LATERAL needs no new keyword. An expression in parentheses may
continue over several lines (see [Layout](#layout)).

`values`, `exists`, `capture` and `scalar` are contextual words: existing
fields, relations and calls with these names keep parsing as before. `in
(vip)` remains a one-item literal list and `exists(recent)` a call; an ORDER BY
item `exists asc` still names a column. Other spellings are syntax errors, for
example `from x:`, a nested `let NAME:`, `let NAME:` after `from`, `capture`
outside the start of a let body, `query q():`, a one-part `scalar r` or
`capture a, b`.

In an EXPLICIT_MODULES project (`schema_version = 2`) a relation let whose body
is a FROM-based, set operation or typed VALUES body, without `capture`, is its
own query block. It is not a module declaration: it cannot be exported or
imported, read from another declaration, or selected by `emit-sql --project` or
`compile_query`, and project SQL emits it as one named CTE like a module-level
table or query. A table or query declares at most 64 lets; each let after the
64th is PIE-S2357 at the let, reported like the temporary diagnostics below. A
let name shares one scope with the module's relation names, including every
relation import binding whether or not it resolves, the other lets of its
declaration and that declaration's JOIN bindings; a let named like any of them
is PIE-S2001 at the let, and inside the declaration a `from`, JOIN target or set
operand with that name then resolves to no relation. A let never hides another
name. The other lets and the body of its declaration may read a let any number
of times, by `from`, a JOIN target, a set operand or a relation read (see
below), whether the let is written before or after them; only a let with
`capture` lines is read exactly once (see below). A let that no block of
its declaration reads is PIE-S2359 at the let. Reads must not form a cycle: a
let reading itself, lets reading each other, or a let reading its own
declaration while that declaration reads the let, directly or through other
lets, is PIE-S2302. Its message follows one cycle of reads, starting with the
member written first, where a declaration's lets count as written before it;
when cycles share members, it names one of them. The declaration body is at
nesting depth 0 and a let read by a block at depth d is at depth d + 1 on its
deepest read path; a let deeper than 16 is PIE-S2360 at the let. These errors
fail the project like any other ERROR. Project SQL emits each let once, after
the lets it reads, and every read refers to that one CTE: two lets reading one
let, or one block reading a let twice, never duplicate it. A let keeps its own
LIMIT: a filter written where the let is read stays outside that LIMIT. A source
read only inside a let is a source of the query like any other: the emission
contract describes it, and the compiled query, source qualification and R2
source requirements include it.

In the same projects an expression can read a whole relation block without
capture: `exists name` and `not exists name` test whether it has a row, `scalar
name.column` reads one of its output columns, and `value in name` and `value not
in name` compare a value with its one output column. The name is a source, a
module table or query (a typed VALUES one included), or a let of the
declaration, found by the same lookup as `from` (an unknown name is PIE-S2301; a
read that would make its block read itself, directly or through its lets, other
reads and inputs, is PIE-S2302 at the read). A read is never a FROM, JOIN or set
input of its block, and every occurrence is its own read: `exists r or exists r`
reads `r` twice, and a let read only this way is read. The read block is checked
like any other block, including columns no one selects; project SQL emits it
once as its own named CTE (a source is read directly) and each read as a
subquery over it with a generated alias `e<n>`. Pietto does not promise whether
or when the database evaluates a read or the read block's expressions. A source
read only through relation reads, or only inside a let read that way, is a
source of the query: the emission contract must describe it, and the compiled
query, source qualification and R2 source requirements include it. A read is
available only in WHERE and in the SELECT of an ungrouped query, including a
JOIN reader, a reader of a set and the let bodies of the declaration; in JOIN
ON, a row `let`, the SELECT of a grouped or aggregate query, HAVING, a
window call or window specification, QUALIFY, ORDER BY or LIMIT it is reported
at the read with its family's code, PIE-S2349 for `exists`, PIE-S2348 for
`scalar` and PIE-S2350 for `in`. Outside a relation body, for example in a type
rule, a shape `check`, a type argument or a VALUES row, a read keeps that
pre-admission code.

`exists r` is a `Bool` that is never None: true when `r` has at least one row.
Project SQL renders it as `EXISTS (SELECT 1 FROM <block> AS e<n>)`, and on MySQL
[compares it with 0](#boolean-existence-with-any) where an outer JOIN needs it
and, as a test that an ON or WHERE must pass, wherever it reads no field of the
outer row.

`scalar r.c` has the type of the column `c` and is always nullable: a read of
no row is NULL, a read of one row is that row's value, and a read of more than
one row is the database's own runtime error, PIE-R3003 with SQLSTATE 21000; no
LIMIT is added. The database raises it only when it evaluates the read: MySQL
skips a read that is compared with a value that is NULL in every row, and under
the query's own `order by` and `limit` PostgreSQL evaluates a read only for the
rows that it keeps, MySQL for every row. An
ungrouped `count()` always has one row, so its read is never NULL at runtime,
but the type stays nullable. A set, an authored JOIN, a
relation reading one of them, a typed VALUES body or a table function (directly
or through a let) and a relation whose own errors leave its columns unknown
cannot be read by `scalar` yet, because their columns are not known before
completion: the read
is PIE-S2348, whatever column it names. A typed VALUES body itself declares its
columns in its header and is read like any other relation. An unknown column of any other relation is PIE-S2102 at the read. A
relation whose errors do not change its columns, for example an error in its
WHERE, is read as usual and reports only its own errors. Project SQL renders
the read as `(SELECT e<n>.c FROM <block> AS e<n>)`.

`value in r` and `value not in r` keep the three-valued logic of the literal
list: the test is true when a row of `r` equals a non-NULL `value`; otherwise it
is NULL when `value` is NULL and `r` has rows, or when `r` holds a NULL;
otherwise, and always for an empty `r`, it is false, so over an empty `r` `NULL
in r` is false and `NULL not in r` is true. Duplicate rows do not change the
result. The result is a nullable `Bool` even when neither side can be NULL; in the
default compile `not in` is never rewritten to an ANTI JOIN, a literal list or
a COALESCE, and WHERE keeps the rows where the test is true. (Rule set `v1`
writes a `not in` that its R1 proves as guarded NOT EXISTS reads instead; see
[Rewrite rules](#rewrite-rules).) A `value` whose type the literal-list
`in` would not accept against the column of `r` is PIE-S2105 at the test, and so
is a read of a block whose columns are known and are not exactly one. A bare
`None` value takes the type of that one column, like a NULL in a literal list.
The columns of a set, an authored JOIN or a relation reading one of them, a
typed VALUES body or a table function are not known before completion, so for
such a block `check
--project` reports none of these, and `emit-sql --project` and `compile_query`
refuse the query with PIE-B1003 `membership_relation_width_mismatch` when it does
not have exactly one output column, with PIE-B1003
`membership_types_not_admitted` when the type or physical carrier of `value`
does not pair with its column, and with PIE-B1003
`expression_evidence_missing` for a bare `None` value, which has no type
there; a literal list whose elements are all null is PIE-S2105 at check. In
the default compile Project SQL renders the read as `(value [NOT] IN (SELECT
e<n>.<column> FROM <block> AS e<n>))`, so an `order by` and `limit` of the read
block stay inside its CTE and no IN subquery carries a LIMIT; under
`--rewrite-rules v1` an R1 site reads the same block three times, as
`(NOT EXISTS (SELECT 1 FROM <block> AS e<n> WHERE e<n>.<column> = value) AND
NOT EXISTS (SELECT 1 FROM <block> AS e<n> WHERE e<n>.<column> IS NULL) AND
(value IS NOT NULL OR NOT EXISTS (SELECT 1 FROM <block> AS e<n>)))`
([Rewrite rules](#rewrite-rules)). On MySQL a `Float` read compares the sums
of both sides with zero ([Float values](#mysql-float-equality)).

In an EXPLICIT_MODULES project a typed VALUES body is also the body of a
top-level table or query. It is its own zero-input relation, read by `from`, a
JOIN target, a set operand or a grouped query. A query that groups the rows of a
JOIN with it is PIE-S2333, because nothing states what makes one of its rows
unique: join in one query and group in the next. Its row schema comes only from its header,
never from a named relation or source. Each column is `name: Type`, never
None, or `name: Type | None`, with Type one of `Bool`, `Int`, `Float` or `Text`
(PIE-S2361 otherwise; a repeated name is PIE-S2001). Each row has one cell per
column (PIE-S2362). A cell is a fixed literal, a signed number included; a
name, a constant's included, parameter, call or other expression is PIE-S2363.
A cell matches its column's declared type and nullability: an `Int` is within
the signed 64-bit range, an integer literal is not a `Float`, and `None`
appears only in a nullable column (PIE-S2364). A body has at most 1,000 rows
and 64 columns (PIE-S2365). Rows keep their order and duplicates, and the
header alone is a zero-row relation with its complete schema. A VALUES body has
no key, no functional dependency and an unknown grain.

Project SQL writes every VALUES column alias and every cell, `NULL` included,
inside a CAST to its column's declared type, so no column name or type is left
to the database; cells are never bound parameters. A VALUES table or let read by
the statement is a CTE, a selected VALUES query is a SELECT over a derived
VALUES table, and a zero-row body is a typed `SELECT CAST(NULL AS ...) ...
WHERE FALSE`. A VALUES body joined or combined with a physical source is
emitted and compiled for PostgreSQL and MySQL. A statement whose only
inputs are typed VALUES bodies also supports SQL generation, export and
[execution](execution.md) on both targets. MySQL verifies that the plan
has no physical read or table function before accepting the empty source
set. It still checks deployment, session, bindings and result metadata.
For a project with no physical reads, the [DuckDB route](execution.md#duckdb-arrow-route)
takes `access=()`. The [SQLite route](execution.md#sqlite-file-route) still
opens and checks the named file. Each target checks its own VALUES subset.
R2 refuses a query with a VALUES body
before connecting (`PIE-R1004`), because a fixed row has no recovery
coordinate.

PIE-S2365 bounds the source only; it does not promise that a body emits.
Project SQL counts every cell, with its CAST and its source ranges, against the
compiler's limits on generated structure and on the size of the public emission
document, and a body over either limit is BLOCKED with PIE-B1007
(`generated_structure_limit_exceeded` or `artifact_byte_limit_exceeded`). These limits bind
long before PIE-S2365: a body of 1,000 rows and 64 columns is always BLOCKED,
and 1,000 rows of short cells emit with only about a dozen columns.

In the same projects a relation let may start with `capture NAME` lines, one
name per line, and is then correlated: it reads the current row of one FROM or
JOIN row input of its declaration body. `NAME` is that body's FROM relation
name or a JOIN binding such as `r` in `let r = rhs` followed by `left join r on ...`; the binder of
an `any(...)` test is not a row input, and neither is the binding
of a table function the body reads (the bindings of its JOINs are). Inside the let body
`NAME.field` reads that field of the outer row; bare names and every other
qualified name keep naming the let's own input, so a captured input is never
found by a bare name and adding a field to an outer input never changes what a
bare name inside the let means. Only FROM and JOIN row fields are captured,
never an outer row `let` value, SELECT output, aggregate or window result. A
captured field has the outer input field's type and nullability, and is nullable
when an outer LEFT, RIGHT or FULL JOIN may null-extend its binding: a
null-extended outer row is read as such. An outer JOIN ON condition does not
narrow a captured field. The columns of a set, an authored JOIN, a typed VALUES
body, a table function, a relation reading one of them and a relation whose own
errors leave its columns unknown are not known before completion: a field read of such a captured
input is PIE-S2369, whatever field it names, and a capture line whose fields are
not read is accepted. The let's own FROM relation is not restricted so: a let
over a set, an authored JOIN, a typed VALUES body or a let reading a table
function reads captured fields in its WHERE and SELECT as usual. In the example above `recent` captures `customers`, the
FROM input of `customers_with_recent_orders`.

Unlike other lets, a let with capture lines is read exactly once, by `exists
name`, `not exists name`, `scalar name.column`, `value in name` or `value not in
name` written in the WHERE, or in the SELECT of an ungrouped declaration body
(the positions of any such read: PIE-S2349, PIE-S2348 or PIE-S2350 elsewhere) or
as the target of a JOIN of that body (LATERAL, below), and every outer row,
duplicates included, gets its own result: a correlated read is never rewritten
to a JOIN, deduplicated by key or decorrelated. A correlated `scalar` read is
NULL for an outer row whose let has no row, that row's value for one row, and
the database's own runtime error for more than one (PIE-R3003, SQLSTATE 21000);
a correlated `in` or `not in` keeps the three-valued logic above for each outer
row, and `not in` is never an ANTI JOIN, under `--rewrite-rules v1` too, whose
R1 reads only a relation without `capture` lines ([Rewrite rules](#rewrite-rules)). The column and width rules of `scalar`
and `in` are unchanged (PIE-S2102, PIE-S2105). Its body is a FROM relation with
an optional WHERE and an ungrouped, window-free SELECT; a let joined LATERAL or
read by `scalar`, `in` or `not in` may also end in ORDER BY and LIMIT (below).
Project SQL emits it inside that read as nested derived tables, `EXISTS (SELECT
1 FROM (SELECT ... FROM (SELECT ... WHERE ...) AS t<n>) AS e<n>)`, `(SELECT
e<n>.c<k> FROM (SELECT ...) AS e<n>)` for `scalar` and `(value [NOT] IN (SELECT
e<n>.c0 FROM (SELECT ...) AS e<n>))` for `in`, in the default compile and under
`--rewrite-rules v1` alike, whose correlated references name
the reading SELECT's own relation alias and column. Where that alias is the
`t<n>` of the let's own derived table, which would hide it, the derived table is
`b<n>` instead. The left value of `in`
renders, and takes its placeholders, before the let. A correlated block is never
a CTE, while capture-free lets and relations stay top-level CTEs, including lets
the correlated let reads. No let reads a let with capture lines (no nested
correlation), so a correlated read nests at most the two derived tables of its
let's body inside its read, three when the let ends in ORDER BY and LIMIT. A
self-correlation, a capture of an input the
let itself reads, is refused: read that relation through another let first and
read the renamed let, for example `let inner:` with an indented `from orders` and then
`capture orders` in a let that reads `from inner`. These forms report:

- PIE-S2366 at a capture line whose name is not exactly one FROM or JOIN row
  input of the declaration body;
- PIE-S2367 at a capture line that repeats an earlier name of the same let;
- PIE-S2368 at a capture line whose name is also an input of the let itself;
- PIE-S2369 at a captured field the captured input does not have, and at each
  field read of a captured input whose columns are not known before completion;
- PIE-S2370 at the let when its body has a JOIN, row `let`, GROUP BY, an
  aggregate in WHERE or SELECT, a window, QUALIFY, HAVING or DISTINCT, is
  a set operation or VALUES body, reads a table function in its FROM (read it
  through another let), or has ORDER BY or LIMIT without being joined
  LATERAL or read by `scalar`, `in` or `not in` (an `exists` read never takes
  them), or an ORDER BY that reads a captured field or an aggregate, and at
  every read of the let other than its first `exists`, `scalar`, `in`, `not in`
  or JOIN in its declaration body, in source order: a later such read or JOIN,
  a FROM or set operand, or any read written in another let, a JOIN of another
  let included;
- PIE-S2371 at a capture line of a let joined LATERAL whose input is not left
  of that JOIN: the let's own JOIN binding or a later JOIN's binding;
- PIE-S2372 at a RIGHT or FULL JOIN whose target is a let with capture lines
  (a table or query that declares such a let reports PIE-S2334 at each
  `any(...)` it contains).

All but PIE-S2369 are reported with the file's pre-admission diagnostics
(below), in one (path, line, column, code) order with them and before the
file's query header checks; semantic analysis then does not run.

Joining a let with capture lines is LATERAL: no new keyword is needed. Its
capture lines then name the FROM input or the binding of a JOIN written before
the JOIN that reads the let, and every row of those bindings, duplicates
included, gets its own rows of the let:

```pietto PIE-S2345 PIE-S2351
query customers_with_their_orders:
    let their_orders:
        capture customers
        from orders
        where orders.customer_id == customers.id
        select:
            order_id = id
    from customers
    let o = their_orders
    cross join o
    select:
        id
        order_id = o.order_id
```

`cross join` pairs each left row with the let's rows for that row; `inner join
... on <condition>` keeps only the pairs for which the condition is true, and a
pure LATERAL INNER JOIN writes `on True`. `left join ... on <condition>` keeps
those pairs and every left row without one, once, with every field of the let
NULL; its ON chooses pairs and never removes a left row, unlike a later WHERE.
The let's fields are then nullable in the JOIN's output, and a later JOIN
condition, WHERE, SELECT or capture line reads them as null-extended, like the
target of any LEFT JOIN. The JOIN's output, its later JOINs and its tail are
those of any other JOIN. A captured field of a let joined LATERAL reads the row
those earlier inputs built, so it is nullable when its field is or when an
earlier LEFT, RIGHT or FULL JOIN may null-extend its binding; a later JOIN never
changes it. Project SQL emits the let as that JOIN's own derived relation,
`CROSS JOIN LATERAL (SELECT ... FROM (SELECT ... WHERE ...) AS t<n>) AS m<n>` or
`INNER JOIN LATERAL (...) AS m<n> ON ...` (`LEFT JOIN LATERAL` for a LEFT JOIN),
whose correlated references name the JOIN's left input alias and column; the let
is never a CTE. A RIGHT or FULL JOIN of such a let is not available yet
(PIE-S2372), nor is any `any(...)` in the table or query that declares it
(PIE-S2334).

The let body is limited as for an `exists` read, except that a let joined
LATERAL may end in `order by` and `limit`, a top-k per left row:

```pietto PIE-S2345 PIE-S2351
query customers_with_their_last_orders:
    let last_orders:
        capture customers
        from orders
        where orders.customer_id == customers.id
        select:
            order_id = id
        order by:
            order_day desc
            id desc
        limit 3
    from customers
    let o = last_orders
    left join o on True
    select:
        id
        order_id = o.order_id
```

Each left row, duplicates included, gets at most that many of the let's rows
for it, the first ones in that order; with `left join` a left row without any
keeps its one null-extended row. The ORDER BY and LIMIT follow the rules of
any relation result: the limit is static, an ORDER BY key names a field of the
let's input (a computed key is refused at emission with PIE-B1003
`order_expression_not_admitted`), and the database chooses which
of several rows that tie on every key fill the last places. With `limit 1`,
when several rows tie on every ORDER BY key, or the let has no ORDER BY, the
database picks one of them: Pietto neither warns nor refuses, and the pick may
differ between runs and between PostgreSQL and MySQL. End the ORDER BY with a
field that is unique among the let's rows, such as a declared key
(`order by:` `order_day desc`, `id desc`), to fix it. `limit 1` is no proof
that a JOIN of the let matches at most one row: an aggregate of the left rows
over that JOIN is refused as a possible fan-out (PIE-S2333), as over any JOIN
that may repeat rows. An ORDER BY that
reads a captured field or an aggregate is PIE-S2370 at the let. A key that is
not a field of the let's input is not available either: an unknown name is
PIE-S2102 `Unknown field: <name>` at the key, and so is one of the let's own
SELECT outputs, whose message adds that this project relation cannot order
by a SELECT output yet. Project SQL
keeps both inside that JOIN's derived relation as one more derived table over
the let's SELECT, which carries each ORDER BY key as an extra column:
`LATERAL (SELECT ... FROM (SELECT ... FROM (SELECT ... WHERE ...) AS t<n>) AS
t<n> ORDER BY ... LIMIT <n>) AS m<n>`.

MySQL 8.4 applies the ORDER BY and LIMIT of a later reader before a JOIN drops
the left rows without a row of the let, unless a condition reads the let. After
the CROSS or INNER JOIN of a let with LIMIT, MySQL SQL therefore tests its first
column, `WHERE NULLIF(m<n>.c0, m<n>.c0) IS NULL`, which every row passes. A let
without LIMIT needs it only where a selected value reads both a field and another
relation, such as `known = customer_id in known_ids`, or is an `lpad` with a
calculated text or width: MySQL SQL then also ends
the let in `LIMIT 18446744073709551615`, which keeps every row. A let that ends
in either LIMIT keeps other JOINs of the query apart from it on MySQL, which
costs time for a query that reads few rows
([MySQL JOINs beside a LATERAL table](#mysql-joins-beside-a-lateral-table)).

A let read by `scalar`, `in` or `not in` may end in `order by` and `limit` the
same way: for each outer row, duplicates included, the read
sees at most that many of the let's rows for it, the first ones in that order,
under the ORDER BY, LIMIT and tie rules above. A `scalar` read of such a let
with `limit 1` is NULL for an outer row without a row and otherwise the value
of its first row, the one the database picks among rows that tie; a larger limit keeps the runtime error for more than one row
(PIE-R3003). Ascending keys put NULL first on MySQL and last on PostgreSQL, so
with a key that may be NULL the first rows can differ. Project SQL wraps the let's derived tables, ORDER BY and LIMIT
included, in the read's own derived table, so no subquery that `in` reads
carries a LIMIT itself: `(SELECT e<n>.c<k> FROM (SELECT ... FROM (SELECT ...
FROM (SELECT ... WHERE ...) AS t<n>) AS t<n> ORDER BY ... LIMIT <n>) AS e<n>)`
and `(value [NOT] IN (SELECT e<n>.c0 FROM (SELECT ... ORDER BY ... LIMIT <n>)
AS e<n>))`. In a WHERE, MySQL SQL compares such an `in` or `not in` with 0
([Boolean existence](#boolean-existence-with-any)).

In an EXPLICIT_MODULES project a table or query body, or a let body, may read
one bounded table function: `from generate_series(start, stop, step) as n`.
The call is its own zero-input relation, read only by the body that wrote it;
`n` names its rows and its only column, an `Int` that is never None, inside
that body (`n` or `n.n`, and a JOIN body reads it with `from n`). The binding is never looked
up as a relation name: another body's `n` or a module relation `n` is a
different thing, and a let of the declaration named like the binding is
PIE-S2001, as for a JOIN binding. A let with capture lines
reads a table function only through another let (PIE-S2370 otherwise), and no
capture line names its binding (PIE-S2366). `generate_series` with exactly three
arguments is the only admitted table function: any other name is PIE-S2373
and another argument count PIE-S2374. Each argument is a fixed integer literal
within the signed 64-bit range, a signed number included; `None`, a Float, a
Bool, a Text, a name, a parameter or any other expression is PIE-S2375 at that
argument. Only when all three are valid, a zero step is PIE-S2376 at the
third argument, and a call whose rows exceed 1,048,576 is PIE-S2377 at the
call; the rows are `abs(stop - start) // abs(step) + 1` (integer division)
when the step points from start to stop, and zero otherwise. A descending series uses a negative step, and a
step pointing away from `stop` gives zero rows. The rows have no key, no
functional dependency and an unknown grain. The function's identity is a
closed catalog entry with explicit determinism and side-effect evidence that
admission consumes; it says nothing about error behavior or evaluation count,
and it does not make the reading body, its other expressions or any scalar
call pure or deterministic. As for a VALUES upstream, a query may group or
aggregate directly over a table-function input; one that groups the rows of a
JOIN with it is PIE-S2333, so join in one query and group in the next.

Project SQL writes each table-function input as a CTE read by its body,
`SELECT "n"."n" FROM pg_catalog.generate_series(CAST(start AS
pg_catalog.int8), CAST(stop AS pg_catalog.int8), CAST(step AS pg_catalog.int8))
AS "n"("n")`: the schema-qualified name and the bigint casts fix the one
`bigint` overload in the SQL itself, and the three values are fixed literals,
never bound parameters. The binding is written as that alias and column, so
each binding longer than 63 UTF-8 bytes, which PostgreSQL cannot spell, is
BLOCKED with `PIE-B1002` (`table_function_binding_unrepresentable`) at its own
input. It is PostgreSQL only: MySQL `emit-sql` and `compile_query` report each
table function BLOCKED with `PIE-B1003` (`table_function_not_admitted`)
at its own input, whether or not the statement also reads a physical source.
Either blocker is reported once per input, in source order, and a MySQL
statement's `scalar` and `in` reads of lets ending in ORDER BY and LIMIT are
refused beside them, in that one source order. PostgreSQL runs a
statement whose only input is a table function under the session-context
qualification of a VALUES-only statement (see [Execution](execution.md)); no
runtime catalog check of the function is made. R2 refuses a query with a table
function before connecting (`PIE-R1004`). PIE-S2377 bounds the series' static
rows; an execution's own `max_rows` still applies. A query whose own body or
one of whose lets reads a table function cannot declare header parameters:
each one is PIE-S2346 (see below).

In EXPLICIT_MODULES the `let NAME:` line, a `capture` line, a typed VALUES
body, a table-function FROM input and an `exists`, `scalar` or `in` read inside
a relation body are admitted, so a let there never receives the temporary
PIE-S2345, a capture line never receives PIE-S2351, a VALUES body never
receives PIE-S2347, a table-function input never receives PIE-S2352 and such a
read never receives PIE-S2348, PIE-S2349 or PIE-S2350; any other unavailable
form inside a let still receives its own code. Single-file checks and
PostgreSQL emission admit the [subset above](#typed-values-and-local-relations-in-a-single-file).
Each unavailable form receives its temporary ERROR diagnostic in every check
mode before any semantic reader runs. The codes are PIE-S2345 relation let,
PIE-S2346 query header parameter, PIE-S2347 VALUES body, PIE-S2348 scalar
read, PIE-S2349 EXISTS reference, PIE-S2350 IN reference, PIE-S2351 capture line and PIE-S2352
table-function FROM input. That run then reports no other
semantic diagnostic. Single-file `check`, `explain` and `emit-sql` report them
from semantic analysis; LEGACY_FLAT and EXPLICIT_MODULES project checks, project
`emit-sql` and `compile_query` report them with the owning file's parse
diagnostics, alongside other files' parse errors.
Entry-query header parameters, `exists`, `scalar` and `in` reads and nested
relations are available only for EXPLICIT_MODULES,
which includes the package modules that a package-root project's commands
compile, the nested-relation spellings below included.

### Nested relations: `collect` and `unnest`

An EXPLICIT_MODULES project reads a relation let of the same declaration as one
nested value with a `collect` SELECT item, and expands such a nested field with
an Unnest let that a JOIN then reads:

```pietto PIE-S2345 PIE-S2801 PIE-S2801
shape Order:
    id: Int
    customer_id: Int

source orders: Order = postgres.table("orders")

query customers_with_orders:
    let recent:
        from orders
        select:
            id
        order by id
    from orders
    select:
        customer_id
        recent_orders = collect recent

query expanded:
    from customers_with_orders
    let o = unnest(customers_with_orders.recent_orders)
    cross join o
    select:
        customer_id
```

`collect` is a word only right after `name =` in a SELECT item, so a field,
function, relation or let named `collect` keeps its meaning and
`collect(recent)` is an ordinary call. `name = collect recent` is a whole SELECT
item.

`collect r` reads a relation let `r` of the same table or query, closed or
with `capture` lines, as the bag of its rows: a row that repeats in `r`
repeats in the value. `r` must end in `order by` (PIE-S2804), and the value
keeps that order; rows that tie on every key have no promised order, so end
it with a unique field such as a key. A let with `capture` lines that
`collect` reads may also end in LIMIT, as for `scalar` and `in`, and is read
once: `collect` counts as its one read beside `exists`, `scalar`, `in` and a
JOIN (PIE-S2370). A Collect read is a SELECT item of a table or query without
GROUP BY or aggregates; in a grouped SELECT or in a relation let it is
PIE-S2803. To collect per group, use the per-group detail route below. A
Collect of a source, table
or query, imported or not, instead of a relation let of the same body is
PIE-S2803 too (a name that is no relation there, such as an alias, value or
window `let`, is PIE-S2301 `Unknown relation`), as is one of a let whose
columns are not known before completion (one that reads a VALUES body, a set
operation, an authored JOIN or a table function, or a let that reads one; a
read of a let that fails, through its own errors or a relation it reads,
reports only that failure), and one of a let with a
field that is not `Bool`, `Date`, `Decimal`, `Float`, `Int`, `Text`,
`Timestamp` or `UUID` of known nullability (a type alias counts as the type
it names) or that is itself collected: there is one collection layer. A field
computed with a binary arithmetic or comparison operator (`id + 1`, `id == 1`,
`1 <= id <= 5`), with `and` or `or`, or with `not`, `-` or `+` over one of
those has no known nullability yet. Completion does not yet order the value by
a key of `r` that is one name alone naming a SELECT output other than a
window's (`order by oid` over `oid = id`): order by the input value
(`order by id`) instead, or the table or query reports PIE-S2333. As in a
`select distinct` relation, a SELECT item that reads a field typed by a shape,
and a `let` bound to one, make a table or query with a Collect read report
PIE-S2333; its `where` may still test such a field.

A Collect value is never None: no rows of `r` is the empty value `[]`, and a
row of `r` whose field is None keeps it, so `[]`, a value with one row whose
field is None (`[{v: None}]`) and an outer JOIN's missing row are all
different things. The value has no comparison, ordering or scalar value: a
reader of the relation may read it with `from` or a JOIN, test it with
`exists` and read its scalar columns, but any other read of the nested field
(in WHERE, JOIN ON, a row `let`, `having`, a window, `qualify`, `order by`, a
SELECT expression, `any(...)`, `scalar` or `in`) other than as the list of
`len`, `sum` or `any` (below), `select distinct` with a
Collect item, and a set operation over it are PIE-S2805. An `order by` key that
names a SELECT output showing the field reads it too. A table or query
without JOIN inputs, a window or QUALIFY may group by it and deduplicate it: a
GROUP BY key that is the nested field as written (`group by xs`,
`group by p.xs`), a SELECT item that names that key, and a `select distinct`
item that is the nested field as it is. Two values are one key when both are
None (an outer JOIN's missing container), or when they have the same number of
child rows and their children, in the collected let's order, are pairwise
`same_value`: so `[1.0]` and `[1.00]` are one key, `[-0.0]` and `[0.0]` are
one key and the key shows one member's value, `[]`, `[None]` and None are
three keys, and `[1, 2]` and `[2, 1]` are two. Because the order decides the
key, the collected let's ORDER BY must end in bare fields of its FROM source
that cover a declared `unique(...)` key of that source and are never None, in
a let without JOIN inputs, grouping, aggregates or DISTINCT; otherwise the key
or DISTINCT item is PIE-S2805 (``Nested relation field xs cannot be a GROUP BY
key: the ORDER BY of its collected let does not end in a declared unique key,
so rows that tie have no promised order.``). Beside a JOIN, a window or
QUALIFY, GROUP BY over a nested field, selecting it with GROUP BY or an
aggregate otherwise, and `select distinct` over it stay PIE-S2805. A later
table or query may select the nested field as it is (`n = parent.nested`)
beside a CROSS, INNER or LEFT JOIN or the Unnest of another collection;
selecting it beside a RIGHT or FULL JOIN, a window or QUALIFY, or in a
relation let is PIE-S2805. Selected without a JOIN and without DISTINCT, it
checks, but `emit-sql --project` reports it BLOCKED (PIE-B1003
`expression_evidence_missing`), whatever else the project reads.

**List operations of one row: `len`, `sum` and `any`.** An EXPLICIT_MODULES
project reads a row's collected field `c.xs` (a field that a `collect` SELECT
item outputs, read through the binding `c` of the FROM input) with three list
operations, each one value per row:

```pietto PIE-S2345 PIE-S2351 PIE-S2801 PIE-S2334 PIE-S2334 PIE-S2334 PIE-S2334
shape Order:
    id: Int
    customer_id: Int | None
    amount_cents: Int
    paid: Bool

shape Customer:
    id: Int
    name: Text

source orders: Order = postgres.table("shop.orders")

source customers: Customer = postgres.table("shop.customers")

query customer_orders:
    let customer_order_rows:
        capture customers
        from orders
        where orders.customer_id == customers.id
        select id, amount_cents, paid
        order by id
    from customers
    select id, name, order_list = collect customer_order_rows

query customer_order_stats:
    from customer_orders
    select:
        id
        order_count = len(customer_orders.order_list)
        paid_count = sum(1 for o in customer_orders.order_list if o.paid)
        total_cents = sum(o.amount_cents for o in customer_orders.order_list)
        paid_cents = sum(o.amount_cents for o in customer_orders.order_list if o.paid)
        has_paid = any(o.paid for o in customer_orders.order_list)
```

- `len(c.xs)` is the number of elements, an `Int`.
- `sum(o.f for o in c.xs)` adds the `Int` field `f` of each element, and
  `sum(o.f for o in c.xs if TEST)` of each element whose `TEST` is True;
  `sum(1 for o in c.xs if TEST)` counts the elements whose `TEST` is True.
  Each is an `Int`; a sum past 64 bits is an error, never a wrap.
- `any(TEST for o in c.xs)` is whether some element's `TEST` is True, a `Bool`.

`for o in c.xs` reads the elements of this row's own list: the body and the
`if` test read only fields of `o` (`o.paid`), each with the type and
nullability of the collected let's field, literals and query header
parameters. Any other name in them, a field of the row itself included, is
PIE-S2334 suggesting to read the row's values outside the generator. A single
name after `in` is a relation or `group` (generators in `any(...)` and
conditional aggregates), never a list: a `sum` generator over a name that is
no relation, `let` or `group` is PIE-S2301 ``Unknown or unavailable generator
source: xs; a row's collected list is read through its row: `for o in c.xs`
`` (in a grouped body, or one whose SELECT items are all aggregates, its hint
is ``for this group's rows write `for o in group` ``), and `len(xs)`
where `len(c.xs)` is admitted is PIE-S2334 at `xs` ``len reads a row's
collected list through its row; write `len(c.xs)` ``. A row whose list is
missing (None, after an outer JOIN) gives None for all three; `[]` gives
`0`, `0` and `False`; an element whose value or test is None adds no value
and no match, so a list of only None values sums to `0`. The results are
None exactly when the list may be missing. `len` of a `Text` keeps its
meaning.

The operations are written in a SELECT item, a row `let` or the WHERE of a
table or query without JOIN, GROUP BY, an aggregate, DISTINCT, a window or
QUALIFY, alone or inside a larger expression (`len(c.xs) + 1`). Anywhere
else (a JOIN query, a relation let, such a table or query, ORDER BY) the read
of `c.xs` is PIE-S2805 as before, now suggesting to read it in those places
and order or group by the output in a later table or query that reads it with
`from`. A JOIN query may select the list itself (`xs = p.xs`) for a later
query to read, and in an INNER, LEFT or CROSS JOIN query that could select it
the suggestion says so (``A table or query with a JOIN reads no list yet:
select the list as it is here, as in `xs = p.xs`, and read it with `len`,
`sum` or `any` in a later table or query that reads it with `from`.``); after
a LEFT JOIN a row without a match has no list. In the WHERE before a later
JOIN a list generator is the parser's PIE-P1000 (``A WHERE before a later JOIN
accepts only conjunctions of any(...) or not any(...); put ordinary row
filters after the JOINs.``). A list `any` reads only its own row's list and is
never a semi-join. `count(c.xs)` is PIE-S2805 suggesting `len(c.xs)`, and so
is `count(xs)` outside a JOIN query; the refused spellings are listed in
[the style page](style.md).

PostgreSQL emits list operations (`emit-sql --project`, `compile_query`,
bundles): `len` reads the list's count column, `sum` and `any` one scalar
subquery each over the element rows of the list's arrays (`ROWS FROM` of one
`pg_catalog.unnest` per child field); a list sum is cast to a checked
`bigint`. MySQL refuses the Collect read a list operation reads (PIE-B1003
`collect_not_admitted`) until a later nested work package opens
it. Single files, which have no
collected field, refuse a generator over `c.xs` with PIE-S2334 naming
`schema_version = 2`; a `schema_version = 1` project refuses every generator.

**The rows of each group.** To collect per group, group in another table
or query `g`, read it with `from g`, and collect a let that captures `g`,
reads the input that `g` groups and matches each group key with
`same_value`. Here `paid_orders` holds the rows that are counted, and both
`per_region` and the let read it:

```pietto PIE-S2345 PIE-S2351 PIE-S2801
shape Order:
    id: Int
    region: Text | None
    amount: Int
    paid: Bool

source orders: Order = postgres.table("orders")

query paid_orders:
    from orders
    where paid
    select id, region, amount

query per_region:
    from paid_orders
    group by region
    select region, n = count()

query region_orders:
    let members:
        capture per_region
        from paid_orders
        where same_value(paid_orders.region, per_region.region)
        select:
            id
            amount
        order by id
    from per_region
    select:
        region
        n
        items = collect members
```

The members of a group are the rows that the let's `where` matches.
`same_value` is True for two None keys, so a group whose key is None gets
its own rows, and each group's value has as many rows as its `count()`.
With `==`, which is never True for a None operand, the None group's value
is `[]` although its count is not 0. When the grouped query filters its
input before GROUP BY, as here, write the filter in a query of its own and
read that query in both places: a let that reads the unfiltered `orders`
lists every row whose key matches, also the rows the filter removed, so its
value can have more rows than the group's count. A `Float` key groups
`-0.0` and `0.0` together, as GROUP BY does, and each member keeps its own
value. A grouped query with an aggregate and no GROUP BY has one group and
no key: the let captures it and needs no `where`. For a nullable `Bool` key, use
`same_value` to keep a member whose key and group key are both NULL.
A group key that is a nested field,
the output of a `collect`, cannot be matched in the let: the let's read of
it is PIE-S2805, as any read of a nested field in WHERE is. A Collect read
in the grouped query itself is PIE-S2803, and its JSON `suggestion` shows
this route.
On PostgreSQL, `emit-sql --project` writes the Collect read as described
below, with the let's `same_value` as `IS NOT DISTINCT FROM`; MySQL
reports PIE-B1003 for it, as for every Collect read.

An Unnest expands a nested field into rows: write `from p`, then
`let o = unnest(p.field)`, then exactly one `cross join o`,
`inner join o on o.total > 10` or `left join o on True`. A query
`let o = unnest(binding.field)` is an Unnest let when a later JOIN of the same
body names it, the body declares `o` only once and the module defines no
`def unnest`; any other `unnest(...)` call is an ordinary call, and
`any(... for x in o)` reads `o` as a relation. The argument is no expression:
`binding` is the FROM input or a CROSS, INNER or LEFT JOIN written before the
let, and `field` is a nested field that a `collect` SELECT item of its relation
outputs, or one that its relation selects from another (`rows = parent.nested`),
which expands to the same rows as in `parent` and emits where that relation selects
it beside a JOIN, by GROUP BY or with DISTINCT. After `let p = parent` and
`from p`, write `unnest(p.nested)`, since `parent` is no binding of the body.
Another binding, a field of another type or one of unknown type is PIE-S2806,
and an unknown field PIE-S2102.

`o` has the fields of the collected let, with their types and nullability, and
`o.total` reads one after the JOIN, in `on`, `where`, the SELECT and
`order by`; name a field that `o` and another input both have with its binding,
such as `o.id` or `p.id`. For each row of the relation so far:

| Its nested value | `cross join o`, `inner join o on ...` | `left join o on ...` |
| --- | --- | --- |
| `[]` | no row | one row, every `o` field None |
| None (an outer JOIN found no row for it) | no row | one row |
| child rows, none of which match `on` | no row | one row |
| k child rows that match `on` | k rows | k rows |

`[]` is zero child rows, None is a missing container and `[{v: None}]` is one
real child row whose `v` is None: a LEFT JOIN's placeholder row is told apart by
the JOIN, never by its fields being None, and after a LEFT JOIN every `o` field
may be None. With `left join`, a condition in `on` keeps every row of the
relation; the same condition in `where` also removes the rows whose placeholder
fails it. The rows have no order, so order the query itself, and a key of the
relation is no longer unique once each of its rows may repeat per child. The
JOIN keeps the rules of any JOIN: a CROSS JOIN takes no `on`, every other kind
needs one (PIE-S2333 names the bindings its `on` would match), and a relation,
import or relation let that is also named `o` makes it `Ambiguous JOIN input: o`
(PIE-S2604), as for an alias let.

Before semantic analysis, PIE-S2807 refuses a RIGHT or FULL JOIN of an Unnest,
a second JOIN of it, any other read of `o` (`from o`, an earlier JOIN, `exists`,
`scalar`, `in`, `not in`, `collect o`, a set operand, `let x = o` or a capture
line), an Unnest in a relation let, and an Unnest beside GROUP BY, an
aggregate, `having`, a window, `qualify`, `select distinct`, `any(...)`, a
Collect read, another Unnest, or a RIGHT or FULL JOIN written before it that
may null-extend its binding, in the same table or query. Unnest in one table or
query, and read it with `from` in another that does the rest.

A project checks Collect reads and Unnest lets; `emit-sql --project` reports
PIE-B1003 for them until their lowering is admitted on the selected target.
A package-root project's modules are checked as a project's, root and
dependency alike. Single files and LEGACY_FLAT projects refuse both spellings
with PIE-S2801, which says how to make a `schema_version = 2` project.

On PostgreSQL, `emit-sql --project` writes each Collect read of the selected
table or query as one LEFT JOIN LATERAL aggregate: a count column with the
field's label, then one array column per child field with the child's label, in
child order. An empty collection is a count of 0 with every array column NULL;
a child row whose fields are all None is a count of 1. A missing outer-JOIN
container has a NULL count and NULL arrays. Whole collections can pass through
named/imported producers, scalar projections and ordinary JOINs. PostgreSQL
admits one CROSS, INNER or LEFT Unnest, with Int, Bool, finite Text, finite Float,
Decimal, Date, Timestamp or UUID children; the final result can retain a sibling
collection. Grouped child producers, query parameters and scalar filters keep
that collection intact. A collection remains unavailable as a scalar operand
or ordering key. A nested GROUP BY key groups by its count column and every
array column (`GROUP BY "s"."c1", "s"."c1_0", ...`), and a nested DISTINCT
field is deduplicated the same way; PostgreSQL compares array elements with
each element type's equality, which is the `same_value` of the decoded
children. MySQL still reports PIE-B1003 for every Collect
and Unnest. The bounded execution domain is specified under
[bounded collections](execution.md#bounded-collect-and-unnest).

### Query header parameters in explicit-module projects

An EXPLICIT_MODULES project admits the header of an entry query whose own body
reads a relation with `from` (not a table function), with or without relation
lets, as long as no let reads a table function:

```pietto PIE-S2346 PIE-S2346
query orders_since(cutoff: Int, label: Text | None):
    from orders
    let next_day = cutoff + 1
    where order_day >= next_day and note == label
    select:
        id
        first_day = cutoff
```

Each parameter names exactly `Bool`, `Int`, `Float`, `Text`, `Date`,
`Timestamp` or `UUID`, or `Decimal(p, s)` with two integer literals
`1 <= p <= 65` and `0 <= s <= p`. Use `| None` for a nullable parameter.
Emission checks [target widths](numeric-types.md#choosing-a-precision-and-scale)
even for unread parameters. PostgreSQL allows the full range, DuckDB
requires `p <= 38` and MySQL requires `s <= 30`.

```pietto PIE-S2346 PIE-S2346 PIE-S2346 PIE-S2346
query recent(start: Timestamp, day: Date, floor: Decimal(9, 2), key: UUID | None):
    from orders
    where start <= placed_at and order_day == day and amount >= floor
    select:
        id
```

A query declares at most 64 (PIE-S2353): any other type, a type argument on
any type but `Decimal`, and a `Decimal` without its precision and scale or
outside those bounds are PIE-S2353 at the parameter, and a repeated name is
PIE-S2001. These declaration checks, the position checks below and the alias
check of an unaliased read run before semantic analysis: each file reports
them after its temporary diagnostics, and semantic analysis then does not
run. In that query's body a bare name equal to a parameter reads the
parameter. A parameter name that is also an input field (a typed VALUES
column of a FROM or JOIN input included), a `let` name, a relation name of the
module, a JOIN binding, a SELECT output or a named window is an error
(PIE-S2354), so a read never changes meaning; a SELECT item that only reads a
parameter needs its own alias. A read is typed as its declaration: a `Date`,
`Timestamp`, `UUID` or `Decimal(p, s)` parameter compares with a field of that
type, and a `Text` parameter is a `Text` operand that is not a literal, so
comparing it with a `Date`, `Timestamp`, `UUID`, `Bytes`, `Json` or enum field
is still PIE-S2105 (see Comparisons; declare the parameter with the field's
type instead).

PostgreSQL project SQL writes a `Decimal(p, s)`, `Date`, `Timestamp` or `UUID` read as a
placeholder in that carrier, `CAST($n AS pg_catalog.numeric(p,s))`,
`pg_catalog.date`, `pg_catalog.timestamp` or `pg_catalog.uuid`, with no binding
check of its own. The existing laws of each type apply unchanged. In a
PostgreSQL project a `Decimal` parameter compares with a `Decimal` of any
precision and scale and with an `Int`, and takes a sign, `+`, `-` and `*` with
either, with the types of [Decimal results](#decimal-results). A `Timestamp`
value on PostgreSQL and MySQL, and a `UUID` value on PostgreSQL,
carries its meaning only from a source field or, for a `Timestamp`, from a
selected `now()`, so selecting such a parameter as an output, itself or in an
expression such as `date_trunc("month", since)`, emits, compiles,
exports and binds, but `execute()` refuses it when it prepares the result and
`save()` when it describes the binding
(PIE-R1004 `QUERY_NOT_EXECUTABLE`, detail `parameter_output_not_admitted`, or
`field_meaning_missing` in a collected `let` beside a `Timestamp` or `UUID`
source field).

MySQL project SQL writes a `Decimal(p, s)`, `Date`, `Timestamp` or `UUID`
read as `CAST(? AS DECIMAL(p,s))`, `CAST(? AS DATE)`, `CAST(? AS DATETIME(6))`
or `UUID_TO_BIN(?, 0)`. It sends canonical text and uses one `?` per read
in rendering order. The zero swap flag keeps the standard order of all
sixteen UUID bytes. A direct UUID parameter output keeps its header
ordinal through compilation and execution. These four types stand wherever
a literal of theirs does, beside a `sum` of an `Int` too, under the rules of
the operator that reads them.

DuckDB project SQL writes a `Decimal(p, s)`, `Date` or `Timestamp` read as
`CAST($n AS DECIMAL(p,s))`, `CAST($n AS DATE)` or `CAST($n AS TIMESTAMP)`.
Direct projections and comparisons with a source field of the parameter's
type are supported. A `Decimal` parameter also compares with a `Decimal` of
another precision or scale and with an `Int`, where one type of at most 38
digits holds both. Precision can reach 38. `execute()` sends a `Decimal`
value as its canonical text. A
`Text` literal beside a `Date` or `Timestamp` field, or in a staged block
any value of those types, must spell one value of that type as a
[top-level constant](#top-level-constants) does, and a number literal beside
a `Decimal` field or value is the exact decimal that it writes; the
[DuckDB Arrow route](spec/duckdb-arrow-route-v1.md#admission) gives every
rule.

DuckDB and [SQLite](spec/sqlite-project-v1.md#uuid-byte-order) projects
also admit a `UUID` parameter in a direct projection, a NULL test, or
`==` or `!=` with a UUID field. Both take `uuid.UUID` values in Python.
SQLite also supports [civil dates and timestamps](spec/sqlite-project-v1.md#civil-dates-and-timestamps).
It has no Decimal parameter mapping.

A read stands wherever a literal of the parameter's type can, directly or
through a `let` binding: in `let` bindings, `where`, JOIN `on`, `having`,
`qualify`, SELECT items, grouped ones included, function and aggregate
arguments, `in` lists, window arguments, the keys of a window, and an ORDER BY
or GROUP BY key that is computed from a field. It also gives a count: the
operand of LIMIT, a window frame offset, the start and count of `substr`, the
`lag`/`lead` offset, the `ntile` bucket count and the `nth_value` position. A
rule that needs the written literal still needs it
([below](#where-a-parameter-cannot-stand)).

```pietto PIE-S2346 PIE-S2346 PIE-S2346 PIE-S2346
query latest(n: Int, back: Int, initial: Text, status: Text | None):
    from orders
    where starts_with(note, initial) and same_value(note, status)
    select:
        id
        moving = sum(amount) window(order by id rows back preceding)
    order by:
        id desc
    limit n
```

A grouped query reads the `let` columns that hold the values:

```pietto PIE-S2346 PIE-S2346
query weighted(weight: Int, bonus: Int | None):
    from orders
    let bucket = amount * weight
    let boosted = amount + bonus
    group by:
        bucket
    select:
        bucket
        n = count(boosted)
        mean = avg(boosted)
    having:
        n >= weight
    order by:
        n desc
```

A nullable parameter bound to NULL makes `boosted` NULL in every row, so `n` is
0 and `mean` is NULL. An ORDER BY key that restates a selected expression
(`order by id + cutoff` with `id` and `s = id + cutoff` selected) reuses that
SELECT value, so its read renders no placeholder of its own, and under
`select distinct` a read counts as a constant leaf. An output that reads a
parameter counts only in HAVING, QUALIFY, ORDER BY and LIMIT; elsewhere its
name reads the input field it may shadow.

A query with parameters is never the input of another
relation, a relation let or the body of a declaration with lets included, nor
read by `exists`, `scalar` or `in` (PIE-S2356). Headers stay PIE-S2346 in
single-file analysis, in LEGACY_FLAT projects, on a VALUES, set-operation or
table-function FROM body and beside a relation let whose FROM is a table
function, whether or not that let reads a parameter.

A count parameter must be declared `Int`, not `Int | None` (PIE-S2358), and
each binding is checked: LIMIT and a frame offset take 0 to
9223372036854775807, a `lag`/`lead` offset is at least 0, and a bucket count
and a position at least 1, all three at most 2147483647 on PostgreSQL. The
start of `substr` is at least 1 and its count at least 0, both at most
2147483647 on PostgreSQL and DuckDB. The
parameter that gives the fill of `lpad` must be declared `Text`, and its value
must be one character. A `lag`/`lead` result with a
parameter offset may be NULL, as for any nonzero offset, even if the binding
is 0. With a `Text` parameter as the default, each binding gives the width of
the result, on MySQL up to 16383 characters:

```pietto PIE-S2346 PIE-S2346
query neighbours(step: Int, fill: Int):
    from orders
    select:
        id
        previous = lag(amount, step, fill) window(order by id)
        bucket = ntile(step) window(order by id)
```

#### Where a parameter cannot stand

| Position | Diagnostic | Reason |
| --- | --- | --- |
| a GROUP BY key that names the parameter itself | PIE-S2355 | the key would be the same in every row; name a `let` computed from a field |
| an ORDER BY key that reads no field, binding or output | PIE-S2355 | the key would be the same in every row |
| an ORDER BY key such as `amount + k` whose value is not selected | PIE-B1003 `order_expression_not_admitted` (`order_key_not_admitted` on DuckDB and SQLite) | the [key's own calculation](#sources-and-relations) takes a written number; select the value (`fee = amount + k`) and order by its name, which PostgreSQL, MySQL and DuckDB admit |
| the digits of `round(x, digits)` | PIE-S2104 | the digits give the result's type |
| the unit of `date_trunc(unit, x)` | PIE-S2104 | the unit selects the SQL |
| a value of a window function (`lag(k, 1)`) on PostgreSQL and MySQL, but for `Int` and `Float` | PIE-B1003 `window_parameter_not_admitted` | every row would have the same value; a literal value is refused there too, with PIE-B1003 `window_value_not_admitted` |
| a value of a window function on SQLite | PIE-B1003 `window_not_admitted` | SQLite takes a field there, and no literal either |
| the default of `lag` and `lead` on PostgreSQL and MySQL, but for `Int` and `Text` | PIE-B1003 `window_default_not_admitted` | as a literal default of these types |
| a `Date` or `Timestamp` default of `lag` and `lead` on SQLite | PIE-B1003 `window_not_admitted` | the default must be an `Int`, `Float`, `Text` or `Bool` |
| an operand of a `Float` `*` or `/` on MySQL | PIE-B1003 `float_operand_parameter_not_admitted` | the [guard](#mysql-float-arithmetic-cell) of the operation writes each operand several times; name the parameter in a `let` (`let r = rate`), which the guard can read again; beside an aggregate, select the aggregate in a relation `let` and name the parameter where the query reads that `let` |
| an operand of an `Int` `/` or `%` on MySQL in which the parameter can hide a NULL or a failure, such as `a / (b - n)` | PIE-B1003 `binary_operator_not_admitted` | the [guard](#int-division) reads the parameter once; name the operand in a `let` |
| the number of a MySQL `sum` form that admits one number alone, such as `having paid >= 0` over a conditional sum | PIE-B1004 `sum_range_proof_missing` | the [form](#mysql-project-sumint-forms) admits no other literal either |
| a column of a MySQL set operation whose width a parameter gives, such as `coalesce(note, k)` or `substr(note, 1, n)` | PIE-B1003 `set_column_parameter_width_not_admitted` | every side must have one physical type, and the width is the bound value's; compute the value after the set operation |
| a `Decimal` parameter, or a value computed from one, as a column of `select distinct` or of a set operation | PIE-S2339, PIE-S2343 `decimal_parameters_missing_or_unpropagated` | only a column of a source brings a checked precision and scale there, so every computed `Decimal` is refused |
| on SQLite, `Int` arithmetic, unary `-` and `abs`, the pattern of `like`, and the width and fill of `lpad` | PIE-B1003 `expression_not_admitted` | SQLite turns an `Int` out of range into a `REAL` without an error, and the pattern, width and fill select the SQL |
| a ROWS offset of a window `sum` on SQLite | PIE-B1003 `window_sum_frame_not_admitted` | the sum must fit its type for every number of rows that the parameter may give |
| the offset of a RANGE frame on MySQL | PIE-B1003 `window_frame_parameter_not_admitted` | MySQL computes the frame's bounds in the type of the bound value, which its driver sends as UNSIGNED, so a bound below 0 is an error; write the offset as a literal |
| `concat`, and a `replace` that can add characters, on MySQL over a column of an earlier stage whose width a parameter gives, such as `lag(note, 1, fill)` in a relation `let` | PIE-B1004 `text_concat_result_bound_missing`, `text_replace_result_bound_missing` | the SQL writes the width of the result; put the parameter in the call itself |
| on PostgreSQL and MySQL, `scalar latest.note` where a parameter gives the width of `note` inside a let with `capture` lines, as an argument of `concat`, `nullif`, `coalesce`, `replace`, `substr`, `lpad`, `lower`, `upper` or `len`, in a conditional or left of `in` | PIE-B1003, PIE-B1004 | such a read does not carry a width that only the binding gives; select it, compare it, or write the call inside the let |
| any `Decimal` parameter on SQLite | PIE-B1003 `parameter_not_admitted` | SQLite has no exact decimal type |

The relation lets of an admitted entry query read its header as its own body does:

```pietto PIE-S2346 PIE-S2346 PIE-S2345
query recent_orders(cutoff: Int, label: Text | None):
    let recent:
        from orders
        let next_day = cutoff + 1
        where order_day >= next_day
        select:
            id
            day_after = order_day + 1
    from recent
    where id > cutoff
    select:
        id
        day_after
```

A bare name equal to a parameter reads it in every FROM-based let of the
query, under the same position rules. The
name must also differ from every let name of the query and from every name
visible in each let's body: its input fields, `let` names, JOIN bindings,
outputs and named windows (PIE-S2354, at the parameter); a let's unaliased
SELECT item that only reads a parameter is PIE-S2354 at the read. A let column
computed from a parameter is an ordinary column for its readers. A let with
`capture` lines is such a let too: its reads render where the let renders,
inside the `exists`, `scalar` or `in` subquery that reads it (on PostgreSQL
also inside the ORDER BY/LIMIT wrapper of a `scalar` or `in` read) or inside
the LATERAL derived table of its CROSS, INNER or LEFT join, ORDER BY and LIMIT
included, and a read in that join's ON renders there. No other declaration
reads the header.

`emit-sql --project` renders every read outside an ORDER BY key as a typed
placeholder under both literal policies (`CAST($n AS pg_catalog.int8)`,
`CAST(? AS SIGNED)`, with the Text collation): PostgreSQL reuses one `$n` for
every read of a parameter, also across the CTE stages of its lets and inside
the subqueries and LATERAL derived tables of its lets with `capture` lines,
MySQL writes one `?` per read in rendering order, and bind-safe literal slots
share the same numbering. Where the SQL of a call writes an argument more than
once, such as `starts_with(note, k)` on MySQL, or the guard of a MySQL
[`sum`](#mysql-project-sumint-forms) its operands three times, or a `sum` or
`avg` of a `Float`, each writing of
a read has its own placeholder, all bound to the one value. So has a read
inside a let with `capture` lines that such an argument reads, as in
`starts_with(note, scalar latest.note)`: the SQL writes the let again too. On
MySQL a `?` inside a let or table that the
statement reads more than once, also through a relation that reads it, can
follow extra spaces that keep the server from binding an earlier value in its
place ([`value_space`](spec/project-cli-json-v2.md)); do not edit such a statement, not
even a table's name. One statement renders at
most 65,535 placeholders, every writing of a read and every slot use counted,
also under a
larger declared `resource_limits` value; more is refused (`PIE-B1007`,
`parameter_occurrence_limit_exceeded`). Calls nested in an argument that the SQL writes
again multiply, so the expressions are counted as they are written, before any
SQL is, and too many are `PIE-B1007` `generated_structure_limit_exceeded`; compute the
inner call in a relation `let` to write it once. The SQL never depends on a value. The unbound
template keeps each parameter's declared carrier; a check that needs the value,
such as the range of `cutoff + 1` or of a later `next_day + 1`, is listed as a
binding obligation naming every parameter it depends on (for a query with
relation lets, also every parameter that a let reads) and runs at every
binding. A query whose parameters are all unread still emits this template;
like any statement that renders no placeholder, it needs no `parameter_protocol`
premise. `compile_query` and `load_bundle` give the unbound template, and
`execute(..., parameters=...)` binds it on every route; saving, relaying,
recovery and saved reads take the same `parameters` (see
[Parameters](execution.md#parameters)).

The result and post-aggregation positions add no other check: their
obligations are `int_range_representable` (the range of `cutoff + 1`) or
`text_result_width` (the width of `lower(label)`), listed at the operation
that needs it. A source Int proves over its whole physical carrier, so over a
BIGINT `amount` the obligation of `amount * weight` holds only for a weight of
0, 1 or NULL, and that of `amount + bonus` only for 0 or NULL. A HAVING or
QUALIFY read renders in the predicate over the aggregate or window stage, and a
group key or aggregate reads the LET column that holds the value.

A window value, an `Int` default and a `Text` default render the same typed
placeholder. LIMIT and a frame offset render `CAST($n AS pg_catalog.int8)` on
PostgreSQL and a bare `?` on MySQL, and a frame that holds a `?` is written in
its window call, once per call. A structural count is int4 on PostgreSQL and renders `CAST(CAST($n AS pg_catalog.int8) AS
pg_catalog.int4)`. MySQL refuses `CAST(? AS SIGNED)` as a `lag`/`lead` offset
or an `ntile` bucket count, so every MySQL count, the `nth_value` position
included, renders a bare `?`. A count binding must lie in the target's
interval: an offset from 0 and a bucket count or position from 1, up to
2147483647 on PostgreSQL and 9223372036854775807 on MySQL (binding obligation
`structural_count_interval`, as for LIMIT and a frame offset), and a binding
outside it is refused before execution. A value argument that is not `Int` or
`Float` and a
default that is not `Int` or `Text` are refused at emission (PIE-B1003), as the
same default literals are ([emission rules](project-package.md#emission-rules)).

## Expressions

Expressions include literals, names and dotted names, calls, parentheses,
unary `+`/`-`, arithmetic `+ - * / %`, comparisons, `like`/`not like`,
comparison chains, `is None`, `is not None`, `in`/`not in` literal lists, `not`, `and`,
`or`, the bounded `Float(value)` and `Text(value)` conversions, and the conditional `when_true if condition else
when_false`. The conditional binds loosest and nests to the right, so
`"a" if n > 1 else "b" if n > 0 else "c"` reads as `"a" if n > 1 else ("b" if
n > 0 else "c")`. There is no `case when ... end` form and no `||` operator;
both are syntax errors (PIE-P1000), and `+` does not join `Text` values
(PIE-S2105): write `concat(a, b)`. Numeric literals may contain separators such as `1_000` and `1_000.25_0`;
they retain the existing length and finite-value bounds. In a single file
an `Int` literal, with a sign written directly before it, lies in the signed
64-bit range from -9223372036854775808 to 9223372036854775807, or a file
with no other error reports PIE-S2364 at it, beside a `Decimal` or `Float`
value too (write such a `Float` with a decimal point); a warning is no such
error, so an `lpad` width or `substr` index beyond the range is PIE-S2385 and
PIE-S2364.

Each subsequent unary `+` or `-` on that integer must also stay in range.
For example, `+(-9223372036854775808)` is valid. In
`-(-(-9223372036854775808))`, the middle minus would produce 9223372036854775808,
so a single file reports PIE-S2364 there even though the final mathematical
result fits. This check follows constant values (including `--set` overrides),
scalar `let` bindings and expanded `def` calls. It stops at a column or
another operation such as addition.

`lower <= value <= upper`
uses the existing inclusive-range semantics, including NULL bounds, and other
admitted comparison chains preserve source order. For a half-open range, such
as the timestamps of one month, write `start <= ts < stop`, which includes
`start` and excludes `stop`; it means `start <= ts and ts < stop`, and SQL
writes it so (`('2026-03-01 00:00:00' <= "seen_at") AND ("seen_at" <
'2026-04-01 00:00:00')`). Such a chain writes each inner operand twice, so one
in the operand of another doubles it at each level.
<a id="nested-chain-limit"></a>The chains inside the copy of
another chain write at most 200,000 expressions again in one file or project; the
file that passes the limit is PIE-P1000, and so is each later file of the project
that nests chains. Compute an inner operand in an earlier table:
a `let` that is read twice at each level doubles too, and is PIE-S2328 past
100,000 nodes.
A single-file expression nests at most 450 levels: each operator,
operand, call, cast or conditional on its deepest path counts one, so a chain
such as `a and b and c` or `x + y + z` nests one level per operand, and a `def`
call counts as its expansion (see [Inline functions](#inline-functions-def)). A
single file with a deeper expression anywhere, a relationship predicate, a
type `ensure` condition and a window frame offset included, fails `check`,
`emit-sql` and `explain` alike with PIE-S2006, and so does `check --project` of a
`schema_version = 1` project with such a file. Any other project is not held to
that bound (see Diagnostics, IR, SQL, and output).

A Text literal is written in double quotes, `"paid"`; single quotes, `'paid'`,
give the same value, and `pietto fmt` writes double quotes. In either form
`\"` is a double quote and `\'` a single quote, so `'it\'s'`, `"it\'s"` and
`"it's"` are one value, as are `'say "hi"'` and `"say \"hi\""`. `\\` is a
backslash and `\n`, `\r`, `\t`, `\b` and `\f` are a line feed, carriage
return, tab, backspace and form feed; any other escape is PIE-P1000, and a
string ends on its line. Single-file MySQL SQL writes a Text literal that
holds a backslash or a control character as its UTF-8 bytes in hexadecimal
with the `_utf8mb4` introducer, as project MySQL SQL writes its Text
literals in hexadecimal: `"a\\b"` is `_utf8mb4 X'615c62'`, which MySQL reads
the same with or without `NO_BACKSLASH_ESCAPES` and compares under the
column's collation as any other literal. Another Text literal stays in single
quotes with each `'` doubled.

<a id="mysql-texts-of-one-statement"></a>MySQL compares two texts that come from
no column under the collation of the connection, which for an ordinary client
ignores case and accents, also where it asks whether two constants or two
expressions of one statement are the same. The SQL of a single file can
therefore give other rows where two of its Text literals differ only in case or
accents, even over columns in `utf8mb4_0900_bin`: where `a` has an index, MySQL reads
`"A" <= a <= "a"` as `a = 'A'`, and it takes `coalesce(b, "a")` and `coalesce(b, "A")`
for one `group by` key. Run such a statement over a connection whose collation compares
code points, `SET NAMES utf8mb4 COLLATE utf8mb4_0900_bin`. Project SQL gives the
right rows over every connection.

Arithmetic (`+ - * / %` and unary `+`/`-`), `not`, `and`, `or`, comparisons,
`like`/`not like`, inclusive comparison chains, `in`, the arguments of the scalar functions
listed below, of the aggregates and of `lag`, `lead`, `first_value`,
`last_value` and `nth_value`, and a `where`, `having`, shape `check` or
index `when` condition read a type alias operand, argument or condition, an
alias chain included, as the builtin type it expands to. The result has that
base type, not the alias: with `type Age = Int`, `type Money =
Decimal(12, 2)` and `type Email = Text`, `age + 1`, `-age`
and `first_value(age)` are `Int`, `sum(amount)` and `max(amount)` over an
`amount: Money` field are a `Decimal`, `lower(email)` is a `Text` that
`count(lower(email))` accepts, and the SQL is that of the same program with
base-typed fields; with `type Flag = Bool`, `where flag` over a `flag:
Flag` field filters as a `Bool` field does. A pair the base type
refuses is refused alike, such as `amount * 2.0` (PIE-S2105),
`count` of an alias of `Any` is PIE-S2314 as `count` of `Any` is, and
`lower(amount)` is PIE-S2104, whose message names the type as written (`got
Money`). An alias of an enum or a shape is not expanded there, but it reads
as that enum or shape where operands need one type or family (a comparison,
inclusive comparison chains, an `in` list, `coalesce`, `nullif` and a conditional's branches),
and an alias of an enum as the enum for an aggregate argument too: with
`type Phase = Status`, `count` of a `Phase` field is PIE-S2314 as
`count` of a `Status` field is (`got Phase (Status)`), and a `Phase` field compares
with a `Status` field.

<a id="decimal-results"></a>A computed `Decimal` has one type, the same in a
single file and a project and on PostgreSQL, MySQL and DuckDB. Its digits and
decimal places follow from those of the values that it reads. An `Int` value
counts as `Decimal(19, 0)`. An `Int` literal written in the operation counts the
digits that it writes: `1` is a `Decimal(1, 0)` and `100` a `Decimal(3, 0)`. A
number that the operation reads by a name, from a `let`, a top-level constant or
a column of an earlier relation, is an `Int` value of 19 digits like any other,
so no value that `--set` gives changes a type.

| Expression | Decimal places | Digits before the decimal point |
| --- | --- | --- |
| `a + b`, `a - b` | the most of the two | the most of the two, and one more |
| `a * b` | those of both together | those of both together |
| `+a`, `-a`, `abs(a)` | those of `a` | those of `a` |
| `round(a, n)` | `n`, or 0 for a negative `n` | those of `a`, and one more when `n` is less than the decimal places of `a` |
| `x if test else y`, `coalesce(a, b)`, `nullif(a, b)`, `max(a, b)`, `min(a, b)` | the most of the values | the most of the values |

So with `amount: Decimal(12, 2)`, `amount + 1` is a `Decimal(13, 2)`,
`amount * 2` a `Decimal(13, 2)`, `round(amount, 1)` a `Decimal(12, 1)` and
`coalesce(amount, 0)` a `Decimal(12, 2)`. Nullability follows the usual rules,
and an alias of a type counts as the type that it expands to. The values of a
branch may mix `Decimal` and `Int`, and the result is a `Decimal`.

A computed value has at most 38 digits, or as many as its widest operand when a
field declares more. Where the table asks for more, the type keeps the decimal
places and has that many digits, and a value that does not fit fails the
statement with PIE-R3003 `decimal_overflow`. No value is ever clamped, wrapped
or rounded to fit. With `price`, `discount` and `tax` of `Decimal(15, 2)`,
`price * (1 - discount)` is a `Decimal(31, 4)`, and
`price * (1 - discount) * (1 + tax)`, which could need 47 digits, a
`Decimal(38, 6)` that fails only for a value of more than 38. An operation
whose decimal places alone pass the limit is PIE-S2116: round an operand first,
as in `round(price * discount, 2) * rate`.

SQL converts a selected value of this kind to its type: in a single file
`amount + 1` is `CAST("amount" + 1 AS pg_catalog.numeric(13, 2))` on PostgreSQL
and ``CAST(`amount` + 1 AS DECIMAL(13, 2))`` on MySQL, so every client reads the
same digits. A stored column that has its declared type needs no conversion, and
a value that reads a bare `Decimal` field, which declares no digits, keeps the
target's own type.

MySQL's `CAST` would clamp a value that is too wide, so MySQL SQL converts a
value that may be with `JSON_VALUE(CAST(price * rate AS JSON), '$' RETURNING
DECIMAL(38, 4) ERROR ON ERROR)`, which reads it once, keeps every digit and
raises error 1690 past the type. In a single file it does so too for a selected
value that reads a `sum` of `Int` values, such as `price * ks` with `ks = sum(j)`:
MySQL computes that sum as a `DECIMAL`, which can pass the 19 digits that the type
counts for an `Int`. A condition or a sort key compares such a product as it is, but
where its digits may pass 57 or the nine groups named below: of values of 57 digits MySQL
adds up fewer than 10^8 within the 65 that it stores. A
project's `sum` of an `Int` fails outside signed 64 bits.

Nor does a single file say whether MySQL holds an `Int` column as a `BIGINT`: a view's
`SUM` is a `DECIMAL`, and a column can be `UNSIGNED`. MySQL then computes an
`Int` `+`, `-` or `*` past 64 bits without an error. A selected value that reads such an
operation over source columns therefore gets all the digits that it can have: with
`price: Decimal(12, 2)`, `price * (qty * days)` is a `Decimal(31, 2)` and its SQL
``CAST(`price` * (`qty` * `days`) AS DECIMAL(50, 2))``, which takes no longer. Past 57
digits, as in `price * (qty * days * boxes)`, it is tested like a value
that reads a `sum`. Each column itself must hold signed 64-bit values, as an
[`Int`](numeric-types.md) does: beside a larger one, which a view's `SUM` or a
`BIGINT UNSIGNED` can hold, MySQL's `CAST` cuts the `Decimal` with no more than
warning 1264. A `nullif` of an `Int` and a `Decimal` stays an integer in MySQL, so over
`UNSIGNED` columns `nullif(qty, price) * days` past signed 64 bits comes out 2^64 too
small without an error; `nullif(coalesce(qty, price), price) * days` is right.
Over 1,000,000 rows of
MySQL 8.4.12, `max` of `price * rate` took 0.61 s, and 0.36 s without the
conversion. MySQL tests such a value again for each place of a statement that reads its
column: with five of them a statement took twice as long. MySQL also holds
at most 30 decimal places, and it drops decimal places without an error from a
`+`, `-` or `*` whose digits fill more than nine groups of nine. Both are
refused: PIE-B1000 in a single file, and in a project PIE-B1002
`decimal_scale_limit_exceeded` and PIE-B1004 `decimal_digits_limit_exceeded`.

MySQL may also compare two exact numbers of different digits in a type that does
not hold both, or round one to the digits of the other's index, and then finds
two unlike values equal, in a JOIN as in `in` over a query and `any(...)`. MySQL
SQL therefore writes such an `==`, `!=`, `in` or `same_value`, and an inclusive
chain, in a form that keeps the values apart:

- a project reads the side with fewer decimal places in the type that holds both,
  ``CAST(`o`.`id` AS DECIMAL(21, 2)) = `p`.`price` ``;
- a single file adds the two bounds, which MySQL does not round:
  `a = b AND a <= b AND a >= b`. MySQL may still warn (1264) of a value that it
  rounded, and with its optimizer switch `batched_key_access`, which is off by
  default, it can drop the bounds and still find unlike values of two such
  `Decimal` types equal. A computed side has the bounds also where its Pietto
  type would hold both values, as `coalesce(price, bound)` with a constant
  `bound: Int = 5`, to which MySQL gives fewer digits. A test that MySQL answers
  from no index or hash stays `a = b`: the condition of a conditional, an
  argument, or a test that is compared itself, as in `1 if a == b else 0`.

Where no type of 65 digits holds both sides, as for a `Decimal(38, 0)` beside a
`Decimal(38, 30)`, the project's side has 65 digits. The result stays exact, but
MySQL warns of a value past them, and `mysql_rows` fails for a warning, with
`internal_protocol_status`. Beside a `Decimal(65, 30)` even that type could make two
values equal, so a project refuses the equality with
`decimal_digits_limit_exceeded`.

Comparisons, inclusive chains and `in` lists compare `Decimal` values of any
digits with each other, with `Int` values and with `Int` literals, exactly. A
DuckDB project compares two such values where one type of at most 38 digits
holds both. `Decimal` with `Float` remains PIE-S2105, and so does a literal
with a decimal point beside a `Decimal` in arithmetic. A project does not emit
the division or the average of a `Decimal` yet.

`/` follows SQL division. `Int / Int` is an `Int` truncated toward zero (`7 /
2` is `3`, `-7 / 2` is `-3`): PostgreSQL emits `a / b`, and MySQL, whose `/`
would return a DECIMAL, emits `a DIV b`, [under a guard](#int-division) that
fails a zero divisor as PostgreSQL does. This holds for the `sum` of an `Int`
too, which PostgreSQL emits as a checked `int8` (see
[Aggregates and grouping](#aggregates-and-grouping)): `s / 2` with `s = 3` is
`1` on both targets. With a `Float` operand the result is a
`Float`, and Pietto never inserts a cast.

<a id="float-division"></a>A `Float` `/` fails the statement where the divisor
is zero (`0.0` or `-0.0`), where the quotient is outside binary64 and where
the quotient of a non-zero value rounds to zero, which Python gives as `0.0`.
A `None` operand gives `None`, also over a zero divisor. To get `None` for a
zero divisor, test it first:

```pietto
shape Sample:
    id: Int
    y: Float
    z: Float

source samples: Sample = postgres.table("samples")

query ratios:
    from samples
    select ratio = y / z if z != 0.0 else None
```

PostgreSQL emits a bare `a / b`, whose own operator fails (SQLSTATE 22012 for
the zero divisor, else 22003). MySQL's `/` gives NULL for a zero divisor and
`0.0` for the rounded quotient, so MySQL SQL writes a guard around it, in a
project and in a single file:

```sql
CASE WHEN (a / b) = 0 AND a <> 0
     THEN CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED)
     WHEN a IS NOT NULL AND b = 0
     THEN CAST(9223372036854775807 AS SIGNED) + CAST(4 AS SIGNED)
     ELSE (a / b) END
```

Each sum leaves `BIGINT`, which raises error 1690 (SQLSTATE 22003), as MySQL's
own `/` does for a quotient outside binary64. In a statement with a LEFT, RIGHT or
FULL JOIN the two sums stand in [a factor of the quotient](#filtered-values). A
single file has no contract
that says how a column is stored, so its first test reads `(a * 1e0 / b) = 0`:
where MySQL computes the quotient as a DECIMAL, as in `amount * 1.0 /
quantity`, the test still computes in DOUBLE and the quotient keeps the digits
that MySQL gives it, also where those are all zero. DuckDB project SQL writes
the same three checks ([arithmetic](spec/duckdb-arrow-route-v1.md#arithmetic)),
and so does SQLite SQL, of a project or a single file ([checked `Float`
results](spec/sqlite-project-v1.md#checked-float-results)).
Which rows a target computes stays its choice, as for a
[Float product](#float-values), but for those that
[a filter removes](#filtered-values) on MySQL.

A MySQL project emits such a `/` of two finite `DOUBLE` values wherever the value
may stand, and nested as [a product](#mysql-float-arithmetic-cell) is. An operand
that a product's guard cannot read again is refused here too, with the same
PIE-B1003 words. Give an operand that is refused a name. In a SELECT item, a
`where` or another `let`, a `let` names it, also where it holds `any(...)`:

```pietto PIE-S2346
query scaled(rate: Float):
    from samples
    let divisor = rate
    select scaled = y / divisor
```

No such `let` takes a read of a relation by `scalar`, `exists` or `in`
(PIE-S2348, PIE-S2349, PIE-S2350). Select an operand that holds one as a column
of an earlier query, such as `select y, rate = scalar big.m` in `table rated:`,
and divide by that column in a query that reads it: `from rated` and `y / rate`.

The earlier query also serves each place that reads no such `let`:

- a JOIN `on`, where the JOIN reads the earlier query; after an INNER JOIN a
  `where` can test the quotient instead;
- `qualify`, which reads a `let` that names a field and, in a query without
  GROUP BY, one computed from fields; only beside a JOIN does it read any other, such
  as a constant or one that reads only a header parameter (PIE-S2332);
- an operand over the row of an `any(...)`, which reads the earlier query then;
- an operand beside an aggregate, such as a bind-safe `2.0` in `sum(y) / 2.0`, where
  the earlier query, or a `let` block where it reads a header parameter, selects the
  aggregate and the query that reads it divides;
- a `let` with `capture` lines, which takes no `let` of its own (PIE-S2370).

A table takes no header parameter, and no relation reads a query that has one
(PIE-S2356), so select an operand that reads one in a `let` block of the query and
read or join that block, as
[the project page](project-package.md#queries-for-what-a-project-refuses) shows:

```pietto PIE-S2346 PIE-S2345
query leading(rate: Float):
    let rated:
        from samples
        select id, y, divisor = rate
    from rated
    select:
        id
        n = row_number() window(order by id)
    qualify n <= 10 and y / divisor > 1.0
```

The query's `order by` key names the whole quotient: `let share = y / divisor`,
then `order by share`.

A chain of relations that each divide the last one's quotient is limited as
[a chain of products](#statements-too-large-for-the-server) is: MySQL merges a
relation into the one that reads it. A project counts a computed `let` as a
relation there. PostgreSQL and DuckDB have no such limit. Write the chain as
one expression instead.

<a id="int-division"></a>An `Int` `/` or `%` fails the statement where the
divisor is zero and the dividend is not `None`, and `/` also where the
smallest `Int` is divided by -1, whose quotient is outside signed 64 bits. A
`None` operand gives `None`, also over a zero divisor. PostgreSQL's operators
do so themselves (SQLSTATE 22012 and 22003), and so do DuckDB's `//` and `%`.
MySQL's `DIV` and `%` give NULL for a zero divisor, and its `DIV` fails the
smallest `Int` by 1, so MySQL SQL writes a guard around them. A project writes
these for `a / b` and `a % b`:

```sql
CASE WHEN b = 0 AND a IS NOT NULL
     THEN CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED)
     WHEN b = 1 THEN a ELSE (a DIV b) END
CASE WHEN b = 0 AND a IS NOT NULL
     THEN CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED)
     ELSE (a % b) END
```

In a statement with a LEFT, RIGHT or FULL JOIN the test for 0 stands in
[a factor of the value](#filtered-values), and an `a / b` has the DECIMAL divisor
below. A divisor that is a literal in the SQL, other than 0 and, for `/`, 1, needs no
guard: `a / 2` stays `(a DIV CAST(2 AS SIGNED))`. Where an operand holds a
guard of its own or reads another relation, and for every guarded `/` of a
single file, the test for 1 gives way to a DECIMAL divisor, `(a DIV CAST(b AS DECIMAL(19, 0)))` (in a single
file `DECIMAL(65, 0)`), by which `DIV` returns the smallest `Int`. Such a `DIV`
does not read the divisor of a NULL dividend, so the test for 0 holds the
divisor's own guards and the operation reads the divisor without them:
`a / (b / c)` fails for a zero `c` also where `a` is `None`, as on PostgreSQL.
An operand that reads a header parameter or a bind-safe `?` stands once, so the
project SQL reads the zero divisor from the NULL that it gives:

```sql
COALESCE((a % ?), CASE WHEN a IS NOT NULL
    THEN CAST(9223372036854775807 AS SIGNED) + CAST(5 AS SIGNED) END)
```

This needs the parts of the operands without a `?` to say where an operand is
NULL. An operand in which a `?` can hide a NULL, such as `a if a > 5 else None`
under `--literal-policy bind-safe`, is refused with PIE-B1003
`binary_operator_not_admitted`. So is one that reads the row through a
capturing `let` in a statement with a `?`, and a `/` that reads a `?` where the
dividend can be `None` and the divisor holds arithmetic, a conversion, `abs` or
a relation read, such as `a / (b - n)` with a parameter `n`: MySQL would not
see that divisor fail. Name the operand first, in a `let` or as a column of an
earlier query, as for a [`Float` quotient](#float-division).

The guard writes an operand twice, so an operand that reads another relation
[reads it twice](#mysql-relations-that-a-statement-reads-twice) too. Of an
`intersect` or `except` whose rows hold no Float that second read is refused with
PIE-B1003 `relation_read_limit_exceeded`, though the program reads the set once. A
`let` cannot hold a `scalar` read or an `in` of a relation, so naming such a
read there avoids neither this refusal nor the ones above. Select the read in a
relation of its own, which takes no parameter, and divide by the output:

```text
query latest:
    from orders
    select id, amount, divisor = scalar top.m

query result(n: Int):
    from latest
    select id, rest = amount % divisor, share = (amount + n) / divisor
```

Only a capturing `let` whose own lines read a parameter has no such way, as a
query with parameters is no input of another relation (PIE-S2356).

MySQL merges relations and `let` steps into one expression, so a guard over the
result of another multiplies what the server computes. A project therefore
refuses more than eight `/`, or thirteen `%`, that each divide the last one's
result, with PIE-B1007 `merged_expression_limit_exceeded`, and a
single file more than twelve or thirteen relations that do so, with PIE-B1000.
To get `None` for a zero divisor on every target, test it in the value itself,
as in `a / b if b != 0 else None`. To leave such a row out, a `where` in the same
relation is enough:

```text
query rates:
    from orders
    where quantity != 0
    select id, rate = amount / quantity

query high:
    from rates
    where rate > 5
    select id, rate
```

An order of quantity 0 does not fail `high`, on MySQL as on PostgreSQL.
[A filter before a value that can fail](#filtered-values) says which filters are
enough, and what to write where one is not. In the other direction, PostgreSQL
computes `b / c` in `a > b / c` where `a` is `None`, and MySQL does not.

<a id="filtered-values"></a>**A filter before a value that can fail.** For an
`Int` `/` or `%`, a `Float` `/` or `*`, an `add_months` and a `Decimal` operation
[whose result is checked](#decimal-results), and on MySQL for an `lpad`, Pietto's
SQL fails the statement where the database alone would give a wrong value. MySQL
merges a relation into the one that reads it and tests the reader's conditions
first: `rate > 5` before `quantity != 0`. Where a condition reads such a value,
MySQL SQL, in a project and in a single file, therefore computes it only for a row
that the filter of its relation keeps:

```sql
CASE WHEN `quantity` <> 0 THEN <amount / quantity, with its check> END
```

A filter keeps a row from failing the statement where the value reads every table
that the filter tests. But for the cases listed further below, these filters do:

- the `where` of the relation that computes the value, of an earlier one whose
  columns the value reads, and of a later one that passes the value on;
- a test of one table in the `on` of an INNER JOIN, such as
  `on r.id == o.id and r.quantity != 0`, also where another JOIN follows;
- a test of the table whose row the JOIN can leave out in the `on` of a LEFT or
  RIGHT JOIN: of `r` in `left join r on r.id == o.id and r.quantity != 0`;
- in a single file, the `having` of a relation of groups that computes the
  value.

The filter of a relation also counts where an outer JOIN, a `let` with a `capture`
or another relation reads it. A value in an `on` has the filters of the relations
that are joined up to there.

A filter that fails itself for a row, such as `where a / b > 1` for a zero `b`, can fail
the statement, also where a later relation has a condition that this row does not meet.

An `Int` or `Float` `+` or `-`, an `Int` `*`, the minus or `abs` of an `Int` and a
result past the largest `Float` fail by MySQL's own error, for a row that a filter
removes as well: MySQL's plan decides. To keep such a row out, write the test into
the value, as in `amount + tax if amount < 1000000 else None`.

MySQL makes an inner JOIN of a LEFT or RIGHT one where a reader's condition, such
as `rate > 5`, holds for no row without a match, and can then start from the
smaller table. It does not see this through a CASE. In a statement with a LEFT,
RIGHT or FULL JOIN the SQL therefore multiplies an `Int` `/` or `%` and a `Float` `/`
or `*` by a factor that is 1 or fails, writes `lower`, `upper` and the test of an `Any`
without a CASE or COALESCE around them, and gives a row that the filter removes, which
no reader sees, a value that is computed with zeros:

```sql
IF(<the filter>,
   IF(`quantity` = 0 AND `amount` IS NOT NULL, <error>, 1) * (`amount` DIV `quantity`),
   `amount` * 0 + `quantity` * 0)
```

MySQL can then also compute a value for a row of the joined table that has no match, and
a failure for such a row fails the statement; filter that table before the JOIN.

The value for a removed row is None where the first one is, as for a row that the JOIN
leaves out, and it neither fails nor makes MySQL warn: `mysql_rows` takes no result with
a warning. For an
`add_months` it is `DATE_ADD(day, INTERVAL months * 0 MONTH)`, for a checked `Decimal`
`CAST((price * rate) * 0 AS DECIMAL(24, 4))` and for an `lpad` `LEFT(name, width * 0)`.

A value that MySQL computes for each joined row, such as `o.amount / r.quantity` of both
tables of a JOIN, an INNER one too, is checked and guarded there where a later relation
tests it: over two million of them such a statement took 2.3 to 6.3 times as long as with
the plain operator.

In a single file the factor gives some columns a type with more digits, which shows
where such a statement fills a table: `sum(amount / quantity)` is a `DECIMAL(62,0)`
there, not a `DECIMAL(43,0)`, `amount * 1.0 / quantity`, which MySQL computes as a
DECIMAL, a `decimal(46,5)`, not a `decimal(26,5)`, and `Text(amount / quantity)` a
`varchar(41)`, not a `varchar(22)`. The values are the same.

Such a JOIN can leave out the row of a filtered relation, and then the value is
computed as for any other row of the JOIN: the SQL tests
``(`r`.`id` IS NULL OR `r`.`kept`)`` or
``(`r`.`id` IS NULL OR `r`.`quantity` <> 0)``, with a column that is never None in the
relation. A relation that MySQL merges and of which a LEFT or RIGHT JOIN reads no such
column [ends in a LIMIT](#mysql-project-values-behind-an-outer-join) instead. In a FULL
JOIN, for a relation that MySQL stores and for a test in the `on`, the SQL tests each
column that the JOIN reads.

MySQL computes what holds no aggregate for each group before the `having`, and
the rest after it. The SQL of a relation with a `having` therefore has no CASE in
an output, but each output with a check reads its group keys by `MIN`, as in
`MIN(amount) DIV MIN(quantity)`, which gives the key itself.

An earlier relation tells its readers which rows it keeps by one more column for
each set of tables that its filters test. Its name is `kept`, or `kept2`, `kept3`,
..., in a project and, in a single file, `__pietto_kept` or the first of
`__pietto_kept2`, `__pietto_kept3`, ... that is free. In a statement with an outer
JOIN a relation can also have a column with a value computed with zeros, `bare1`,
`bare2`, ... or `__pietto_bare`, `__pietto_bare2`, .... An aggregate or a window
reads such a value without the CASE, since MySQL has only the rows of the `where`
there.

MySQL stores the rows of a relation with groups, a window, a `distinct` or a union.
It still tests a reader's condition on a key of the groups or of the window, or on
any column of a `distinct` or a union, on the rows below that relation, after the
filters there. In such a condition the value has the CASE only where one of these
filters reads a column that the value does not. The column that tells which rows
are kept is then one more key of the groups and of the window; its value is the
same in every row, so it changes neither. Any other statement keeps its SQL.

Some filters are not enough. The SQL has no CASE for them, so MySQL's plan decides
whether the statement fails for a row that they remove:

- one that tests a table which the value does not read, such as
  `where o.day > r.start` for `r.amount / r.quantity`. Nor does the filter of
  `rates` count for `100 / o.quantity` over
  `inner join rates on rates.quantity == o.quantity`. Filter the table of the value,
  in the same relation or before it;
- one that reads another relation (`any`, `in`, `scalar`), holds a header
  parameter or a bind-safe `?` or, in a project, calls `now()`: the SQL cannot
  test it twice;
- a comparison of two tables in an `on`; write it in a `where`;
- a test of a captured column in a `let` with a `capture`, such as
  `where r.id == o.id and o.quantity != 0`; filter the captured relation before it;
- a filter in or before a `let` with a `capture` that a LEFT JOIN reads, for a value
  that is computed after this JOIN; compute the value in the `let`;
- for a value inside an `any`, the filter of the relation that has the `any`; filter
  its rows in a relation before it;
- a test in the `on` of a FULL JOIN; filter the relation before it. A LEFT or
  RIGHT JOIN keeps each row of its other table, whatever its `on` tests of it;
- one that can fail itself, after one of these;
- one in the `where` or `having` that holds the value itself, also in a `let` that
  it reads: `where a / b > 5 and b != 0`. In the plans that were tried a test in front,
  `where b != 0 and a / b > 5`, holds, but not where a JOIN compares `b` with a column
  of another table, which MySQL then tests in its place, nor in an `any` over a relation
  with an outer JOIN: put it in an earlier relation;
- in a project, one after a relation that also has an `lpad` of a computed text, such as
  `lpad(lower(name), 5, "0")`: MySQL stores that relation first. Put the filter into it;
- a test in the `on` of a LEFT or RIGHT JOIN of the table that can have no row, where
  each column that the JOIN reads of the tested table can be None; filter it before the
  JOIN;
- in a single file, one of a relation that a LEFT or RIGHT JOIN reads, for a value that
  fails for None too, such as `7 % coalesce(k.v, 0)`, where the removed row has None in
  each column of the relation that the reader reads;
- in a single file, one before a `group by` key that can fail, in a relation that
  has windows over its groups;
- a `qualify`: MySQL computes each output, with its check, before it knows which rows
  the window keeps. Select the operands there and compute the value in a relation
  that reads it;
- one past the first 200 or so names, constants and operations that MySQL makes
  of the filters once it has merged the relations.

The filters make the SQL longer, and count for the
[size limits](#statements-too-large-for-the-server). In a chain of relations that
each filter their rows and divide the last one's column, both a single file
and a project are refused up to three relations sooner than without filters, and up to
six where each filter divides that column too. Each
value that a condition reads holds a copy of the filter where a project has no
`kept` for it, and a single file always. A constant counts as one of the 200 at
any length, so a `where` with a list of 190 long texts and sixty tested values make
a statement of megabytes, and many values through many filters pass the limit of
the SQL's length (PIE-B1000, or PIE-B1007 in a project). MySQL also tests the filter
again for each such value of a row that it reads: next to a costly one, such as
`matches(...)`, a statement took 1.5 to 2.6 times as long.

PostgreSQL and DuckDB SQL has no such test around a value, and these databases choose the order
themselves. In the plans that were tried, both keep a row out by a comparison of
its own fields with constants, such as `quantity != 0`. At its default settings,
PostgreSQL fails behind a filter that costs more than the reader's test, such as
`quantity < 0 or quantity > 0`, that compares two tables of a JOIN, or that reads
another relation. DuckDB fails behind `in` a relation, and where a `let` or an
earlier relation computes the value and the later filter can fail itself, such as
`abs(quantity) + abs(quantity) > 0`. On each target, in each of these cases, a
conditional in the value holds: `amount / quantity if quantity != 0 else None`.

Because Python's `/` keeps the fraction, every `/` whose two operands are
`Int` (an alias of `Int` included) reports the warning PIE-S2106 in every check
mode, where it is written: once in a `def` body, not at its calls, and in a
`let` value, not where its name is read; it checks and emits as before. It is
reported in single files and LEGACY_FLAT projects. To keep the fraction of an
`Int` division, convert explicitly:

In PostgreSQL project emission, `Float % Float` is the finite binary64
truncating-quotient remainder (`fmod`): its magnitude is less than the
divisor's and its sign, including zero's sign, follows the dividend. It uses
an exact binary64-unit lowering, not PostgreSQL's nonexistent float8 `%` or a
Float-to-Decimal conversion. `Int % Int` is the remainder of the truncating
`Int` division, so its sign follows the dividend (`7 % 2` is `1`, `-7 % 2` is
`-1`, `7 % -2` is `1`). A zero divisor raises 22012 on PostgreSQL.

A MySQL project emits `Int / Int` and `Int % Int` for signed integers with
established physical bounds, wherever PostgreSQL's may stand, under the
[guard](#int-division) above and but for the operands that it refuses there.
When both operands of `%` are `SMALLINT` or computed signed values that may have
a narrow display width, Pietto casts the first operand to `SIGNED`. This
preserves a signed 64-bit result through a derived table or DISTINCT.

MySQL admits `Float % Float` over two `DOUBLE` fields in one `0.1.12` (Phase77 S15)
cell only: the `%` is the whole value of a SELECT item of the `query` or
`table` that `emit-sql --project` emits, its operands are fields of a source
declared in the query's own module, read by name (`a` or `nums.a`, also in
parentheses), and every other SELECT item is a direct read of a `BIGINT` or
`DOUBLE` field of that source or another such `%`. As written the query
reads that source directly and holds no `let`, WHERE, window, JOIN,
GROUP BY or aggregate, HAVING, DISTINCT, ORDER BY, LIMIT, read of a header
parameter, bind-safe `?`, set operand or read of another relation, and
no operand or item is a `def` argument. The SQL is the bare `(a % b)`, which
MySQL computes as `fmod` for `DOUBLE`; a zero divisor returns NULL there,
so the result's nullability is unknown. Single-file PostgreSQL and MySQL
Float `%`, every other MySQL Float `%` (a literal operand, `(a % b) + n`, a `%`
beside `s = a + b`, beside a comparison or beside a `DECIMAL`, text or `INT`
field, or under a WHERE), mixed Int/Float and Decimal `%` stay refused, and a
statement still refused reports exactly the blockers it has without this
cell.

```pietto PIE-S2106
shape Order:
    id: Int
    amount: Int
    quantity: Int

source orders: Order = postgres.table("orders")

query rates:
    from orders
    select:
        whole = amount / quantity  # PIE-S2106 warning: truncates
        exact = amount * 1.0 / quantity
        approximate = Float(amount) / quantity
```

`amount * 1.0 / quantity` keeps the decimal digits the target computes
(PostgreSQL `numeric`, MySQL DECIMAL), and `Float(amount) / quantity`
divides binary floating-point values. Any other known operand type, such as
`Text`, `Bytes`, `Json`, `Any` or an enum, is PIE-S2105, as for `+`, `-` and
`*`. A `Decimal` division by zero follows the target: PostgreSQL
raises an error, while MySQL's `/` returns NULL. An [`Int`](#int-division) and
a [`Float` one](#float-division) fail on both. Single-file MySQL
`CONCAT` and `REPLACE` also return NULL for a result longer than
`max_allowed_packet`; Pietto still types them by their arguments. Division
with a `Decimal` operand is not specified yet: it
has no result type and emits a bare `/`, so each target applies its own
numeric division (on MySQL with `div_precision_increment` more decimal
places than the dividend, 4 by default; see `avg` under
[Aggregates](#aggregates-and-grouping)). A project gives such a quotient
no type, so its relation is PIE-S2333, whose message names the division and
the way to it: a single file emits it, but a quotient that reads an aggregate,
such as `sum(a) / sum(b)`, only in a query that reads the aggregates from an
earlier one. The quotient is still a number, as are arithmetic over it
and numbers, `abs` of it and a `coalesce`, `nullif` or conditional of such
numbers, where a `None` takes their type, also through a `let` name (a
column of another relation that holds one is of unknown type there), so a use
that takes no
number is refused as it is for an operand of each numeric type: with
`amount: Decimal(10, 2)` and `label: Text`,
`where amount / 2`, `where coalesce(amount / 2, 0)` and
`where coalesce(amount / 2, None)` are PIE-S2202; `amount / 2 + "x"`,
`amount / 2 == "x"`, `amount / 2 like "x%"`, `amount / 2 in ("x", "y")`,
`"a" <= amount / 2 <= "z"`, `not (amount / 2)` and
`label if amount > 1 else amount / 2` are PIE-S2105, as is
`abs(amount / 2) + "x"`; and `lower(amount / 2)`, `lower(abs(amount / 2))`,
`year(amount / 2)` (`got numeric`) and
`coalesce(label, amount / 2)` are PIE-S2104, in a single file and in an
EXPLICIT_MODULES relation (one with JOIN inputs may fail closed with
PIE-S2333 instead). Where a number fits, it is accepted beside numbers of any
type, so a single file accepts `amount / 2 > 1`, `amount / 2 + 1`,
`(amount / 2) % 2.5`, `amount / 2 in (1, 2.5)` and `abs(amount / 2)`. Beside
another operand of unknown type, other than such a `None`, arithmetic, a
comparison, `like`, inclusive comparison chains, `in`/`not in`, a conditional's branches,
`coalesce` and `nullif` do not check the quotient, as they do not check an
operand of any numeric type there; a parameter that takes no number refuses
it also beside an argument of unknown type. Semantic support is intentionally
narrower than parsing for some type/operator pairs; rejected pairs use diagnostics
rather than implicit conversions. A `None` operand of `+`, `-`, `*`, `/` or
`%`, also a `let` name bound to it, takes the other operand's type, which the
operator must accept: `n + None` is accepted, while `label + None` with a
`Text` field is PIE-S2105, as `label + label` is. The result, always null, has
the type that the operator gives two operands of that type, as its typed twin
does: with `Int` fields `n` and `f1`, `n + None` is an `Int` (so MySQL
divides `(n + None) / 2` with `DIV`), and `trim(None % f1)`,
`lower(None + n)`, `(None + n) == "x"` and `where None + n` are refused as
`trim(f1 % f1)` and the others are, while with a `Decimal` field `d`,
`None / d` is a number of unknown type, as `d / d` is. Beside numbers of
other types, such an always-null number takes the widest of their types
(`Int`, then `Decimal`, then `Float`), nullable, in `+`, `-`, `*`, `/`, `%`,
a sign, a conditional's branches, `in`, `coalesce` and `nullif`, as
PostgreSQL and MySQL convert `Int` to `Decimal` and either to `Float` where
they need one type: with a `Float` field `fl`, `(None + d) + 1.5` and
`(None + n) if b else 1.5` are a `Float`, `coalesce(None + d, n)` is a
`Decimal` and `sign(None + fl)` an `Int`, while `d + 1.5`,
`n if b else 1.5`, `coalesce(d, fl)` and `sign(fl)` are refused. The remaining
operands that are not always null must satisfy `in` and `coalesce`'s original
type rule, so `coalesce(d, None + n, fl)` and `d in (fl, None + n)` are refused as
`coalesce(d, fl)` and `d in (fl, 1.5)` are. An always-null Float does not
qualify the PostgreSQL project-only Float remainder, so `(None + fl) % 2` is
still PIE-S2105. A
nullable numeric `def` parameter also takes such a number of another numeric
type, and the call is typed with that number in place, as its SQL is: with
`def fn(x: Float | None) -> Float | None: return x`, `fn(None + n)` is an
`Int`, while `fn(n)` and, with a `Text | None` parameter, `tn(None + n)` are
PIE-S2395. This expression relaxation applies to single-file and project
checks alike. A `def` body, typed with its declared parameter types, must
still have its declared result type (PIE-S2402). A relation whose SELECT
output is such an always-null number completes in a project as in a single
file, so the relations that read it report their own errors.

A single file has no storage contract. A PostgreSQL column declared as
`Int` can be `smallint`, `integer` or `bigint`. When both operands of an
`Int` operation can be narrower than `bigint`, single-file PostgreSQL SQL
casts the left operand to `bigint` before `+`, `-`, `*` or `%`. It does
the same for `/` over a potentially narrow column and casts such an
operand before unary `-` or `abs`. For example, `qty + 1` becomes
`CAST("qty" AS bigint) + 1`, so an `integer` value of 2147483647 gives
2147483648. Inside `sum(qty * 2)` the multiplication itself uses `bigint`.
Division still truncates toward zero. Division or remainder by zero and
a result outside signed 64 bits can still raise a PostgreSQL error.

The same rules apply to arithmetic on a column read from another
relation, including a projected literal or an `ntile` result. A direct
read, `min(qty)`, `max(qty)`, `lag(qty)` and the ordered aggregates
`first(qty, order by id)` and `last(qty, order by id)` keep the column's
width. In `max(qty) + 1` and `first(qty, order by id) + 1`, the cast
widens the aggregate result before the addition. A field of unknown
type gets no inferred storage width.

PostgreSQL types `length()` and small integer literals as `integer`.
Single-file SQL uses `CAST(length(s) AS bigint)` for `len(s)` and
`CAST(-2147483648 AS bigint)` for the smallest `integer` literal.
`1024 * 1024 * 1024 * 4` becomes `((CAST(1024 AS bigint) * 1024) * 1024) * 4`.
A quotient such as `7 / 2` needs no cast. A `min` or `max` argument
that can be a small integer literal through a `let` is cast as before
(`MAX(CAST(5 AS bigint))` after `let w = 5`).

SQL types an always-null number as Pietto does. Single-file SQL writes a
`None` operand of `+`, `-`, `*`, `/` or `%` as a NULL of the type it takes,
`CAST(NULL AS bigint)`, `numeric` or `double precision` on PostgreSQL and
`CAST(NULL AS SIGNED)`, `DECIMAL` or `DOUBLE` on MySQL (an untyped NULL is
`integer` in PostgreSQL's `NULL * 2`, `numeric` in `NULL - 3.0`, and
`DOUBLE` in MySQL's `n + NULL`), so MySQL divides `n / None` with `DIV`; and
it casts an always-null `Int` or `Decimal` operand of a `Float` result of
arithmetic, a conditional, `coalesce` or `nullif` to `double precision`
(MySQL `DOUBLE`), as `CAST((CAST(NULL AS numeric) + "d") AS double
precision) + 1.5` for `(None + d) + 1.5`, where SQL would otherwise keep the
decimal type of the literal `1.5`. An untyped NULL, as in `None + None`,
stays `NULL`. A `let` name bound to `None` is typed at each read as an
inline `None` there, so `amount + k` after `let k = None` writes
`"amount" + CAST(NULL AS bigint)`. Project SQL (`emit-sql --project`)
emits `Int` arithmetic with a `None` operand on both targets with the NULL
cast to the target's `Int` carrier, `("s0"."amount" + CAST(NULL AS
pg_catalog.int8))` on PostgreSQL and `` (`s0`.`amount` + CAST(NULL AS
SIGNED)) `` on MySQL; the column is in that carrier (`pg_int8`,
`my_signed_int`) and claims the single value 0 as its `int_range`, which
holds for no row, so a sign or arithmetic over it is held to no range of
the other operand. Other always-null numbers stay refused with the rule
they miss: `Float` arithmetic (`float_operand_not_admitted`),
`Decimal` arithmetic (`decimal_operand_not_admitted`), a
`coalesce` or conditional of numbers of different types
(`call_signature_not_admitted`, `conditional_not_admitted`),
and arithmetic over a `let` name bound to `None`
(`expression_evidence_missing`).
PostgreSQL types no
arithmetic whose every operand is `None`, so single-file PostgreSQL emission
refuses `None + None` and `-None`, also as `coalesce(-None, n)` or as
`twice(None)` with `def twice(x: Int | None) -> Int | None: return x + x`
(PIE-B1000); MySQL emits them. PostgreSQL types a conditional, `coalesce` or
`nullif` whose every value is `None` as `text`, so single-file PostgreSQL
emission also refuses one (PIE-B1000) as an operand of an arithmetic, `and`,
`or`, `not` or sign operator, as a `where` condition or a conditional's
condition, as the argument of `abs`, `sign`, `year`, `month`, `day`, `hour`
or `minute`, such as `coalesce(None, None) + 1`, and beside an operand of a
known type that is not `Text`, an enum or `Any` in a comparison, inclusive comparison chains, an
`in` list, `coalesce`, `nullif` or a conditional's branches, such as
`coalesce(None, None) == 1` or `coalesce(None if b else None, n)` with an
`Int` field `n`; MySQL emits them too. As a conditional's branch, a
`coalesce` or `nullif` argument or an `in` operand, such a value takes the
type of the values of known type beside it, as `None` does, so the expression
around it is checked: with a `Text` field `t2`,
`(t2 if b else (None if b else None)) + 1` and
`coalesce(t2, coalesce(None, None)) == 1` are PIE-S2105, as
`(t2 if b else None) + 1` is, and so is `v + 1` in a relation that reads
`v = t2 if b else (None if b else None)`.

Comparisons and inclusive chains such as `lower <= value <= upper` require operands from one family: numeric (`Int`,
`Float`, `Decimal`), `Text`, `Bool`, temporal (`Date`, `Timestamp`), `UUID`,
`Bytes`, `Json`, one enum or one shape. A type alias operand is checked as the
type it expands to, an alias of an enum or a shape as that enum or shape.
Other known pairs, such as an `Int` field compared with `"x"`, a `Bool` field
compared with `1`, or an enum field compared with `1` or with a field of
another enum, report `PIE-S2105` in every check mode. Operands typed `Any`
are not checked. A `Text` literal, or a `let` name bound to
one, also compares with `Date`, `Timestamp`, `UUID`, `Bytes` and `Json`,
because a text literal is the only constant form for those types (whether it
is a valid constant of the type is not checked until typed constants are
decided), and an enum compares with a `Text` literal that is one of its
labels, such as `status == "active"` with `status: Status`. Any other `Text`
operand, such as a field or a call, is PIE-S2105 against those types and an
enum, and so is a `Text` literal that is not a label against an enum:
`born == name` with `born: Date` and `status == "gone"` are refused, as
PostgreSQL has no `date = text` operator and a PostgreSQL enum column rejects
a value that is not one of its labels.

<a id="date-and-timestamp-literals"></a>
A PostgreSQL or MySQL project reads a `Text` literal beside a `Date` or a
`Timestamp` as the value it spells, in `==`, `!=`, `<`, `<=`, `>`, `>=`, an
inclusive chain, an `in` or `not in` list and `same_value`; a literal tested
against a relation (`"2024-03-01" in days`) stays refused: filter by it with
`where any(r.day == "2024-03-01" for r in days)`. The SQL casts the
literal to the type beside it: with `born: Date`, `born >= "2024-03-01"` compares `born`
with the literal in `CAST(... AS pg_catalog.date)` on PostgreSQL and in
`CAST(... AS DATE)` on MySQL; beside a `Timestamp` the type is
`pg_catalog.timestamp` or `DATETIME(6)`. The text writes the value in full, as
a [top-level constant](#top-level-constants) does: `"2024-03-01"` for a `Date`,
`"2024-03-01 12:30:00"` with up to six fractional digits for a `Timestamp`. Any
other text, such as `"2024-3-1"`, `"2023-02-29"` or a date alone beside a
`Timestamp`, is BLOCKED with PIE-B1003 `comparison_types_not_admitted`,
`between_types_not_admitted` or `membership_types_not_admitted`, as is a
`let` name bound to a literal. A single file takes any text and leaves its
reading to the server, but for MySQL, as [the next paragraph](#mysql-texts-beside-times)
says. Under the bind-safe literal policy the slot stays
`Text`; a value bound to it that does not spell such a value is refused with
PIE-R1004 `slot_value_out_of_range`. These projects also compare a `Date` with a
`Timestamp`, where the `Date` is the midnight that begins it: `born == at` holds
for `at` at 00:00:00 of that day alone. On MySQL the project SQL of a comparison,
an inclusive chain or `same_value` of the two writes the `Date` as
`CAST(born AS DATETIME(6))`, so it uses no index on the `Date` column. MySQL
would round the `Timestamp` to a day for a lookup in such an index, its own on a
relation that it stores included, and take `2024-01-31 23:59:59.5` for
2024-02-01. A single file writes a second test instead, as follows.

<a id="mysql-texts-beside-times"></a>In a single file for MySQL, a text beside a
`Date` or a `Timestamp` is written in that type, with the value that PostgreSQL
reads, unless all such texts of the statement write their values in full and
alike: all as `2024-02-01`, all as `2024-02-01 12:00:00`, or all with the same
number of digits of a second, up to six. So `day == "2024-02-01"` alone keeps its
text, and `day == "2024-02-01" and at >= "2024-02-01 12:00:00"` writes
`DATE '2024-02-01'` and `TIMESTAMP '2024-02-01 12:00:00.000000'`. MySQL 8.4 needs
this for two reasons. Where two texts equal one value it compares the two as
texts, so `coalesce(day, due) == "2024-02-01" and coalesce(day, due) == "2024-02-01 00:00:00"`
found no row. And it compares a `Date` with the time that a text holds, where
PostgreSQL drops that time: `day == "2024-02-01 12:00:00"` is
`day == "2024-02-01"`.

Such a text writes the year in four digits and the month and the day in one or
two, with `-` between them. A time may follow after `T` or a blank: hours and
minutes, then perhaps seconds with any number of digits after the point, and an
offset such as `Z` or `+02:00`, which PostgreSQL drops too. `24:00:00` is the
midnight that ends the day. Any other text is written as it is, and the two
servers may differ on it: MySQL refuses some that PostgreSQL reads, such as
`"Feb 1, 2024"`, and reads others in another way: beside a `Date` it keeps the
time of `"2024/02/01 12:00:00"` and `"2024-02-01 12:00:00 UTC"`, and beside a
`Timestamp` it drops the `PM` of `"2024-02-01 01:00:00 PM"`. A text beside an
`Any` field counts as one of the statement's texts but stays as it is, since
nothing says which type the field stores, so both faults remain there, as they
do beside a field of a source without a shape. Declare the field `Date` or
`Timestamp` in the shape of its source.

<a id="mysql-comparisons-of-two-types"></a>In a single file for MySQL, a comparison of two types also carries a test that
MySQL cannot lose. MySQL 8.4 looks a value up in a key of the other side's
type, rounds it to that type (`1.5` finds an `Int` 2, and half a second before
midnight finds the next `Date`) and may then drop the test; it builds such keys
on the relations that it stores, so this needs no index of yours. In a hash
JOIN it compares two numbers in the larger `p` and the larger `s` of both and
cuts a longer one to that, and beside a `Float` it compares two exact numbers
that are one `DOUBLE` in more than one way.

| Operands `a` and `b` | `a == b` | `a != b` |
|---|---|---|
| `Int` and `Decimal`; two `Decimal(p, s)` whose most digits before the point and most digits after it add up to more than the larger `p`, or whose digits before the point differ but take as many bytes in MySQL; a `Decimal` declared without `(p, s)`, or a computed one that MySQL gives other digits than its [one type](#decimal-results), beside another `Decimal` | `a = b AND a <= b AND a >= b` | `a < b OR a > b` |
| `Date` and `Timestamp` | `a = b AND CAST(a AS DATETIME(6)) = b` | `CAST(a AS DATETIME(6)) <> b` |
| two `Timestamp` values, whose columns may keep different digits of a second | `a = b AND CAST(a AS DATETIME(6)) = CAST(b AS DATETIME(6))` | the second test with `<>` |
| `Int`, `Decimal` or `Any` and `Float` | `CAST(a AS DOUBLE) = b`, and so every other test of the two | `CAST(a AS DOUBLE) <> b` |
| `Any` and `Any`, `Int`, `Decimal`, `Date`, `Timestamp` or a `Text` literal that starts as a number or a time and is not one of digits and `-` alone, such as `"2024-01-31 10:00:00"` | `a = b AND COALESCE(a = b)` | `COALESCE(a <> b)` |

In a statement with a LEFT, RIGHT or FULL JOIN the last row has `(a = b) + 0` in place
of `COALESCE(a = b)`, for which MySQL would [keep the outer JOIN](#filtered-values).

A `Float` counts here as what MySQL computes. A `Float` field is a DOUBLE, and so
is a value computed from one, a `Float(...)` cast, an `avg` of an `Int`, a `sum`,
`avg`, `stddev`, `pstdev`, `variance` or `pvariance` of a `Float`, arithmetic on
`None`, a `lag` or `lead` whose default is one, and a value computed with a literal
whose size, without its sign, is below 0.0001 or from 10000000000000000.0 on, `0.0`
excepted, which MySQL reads as a DOUBLE. A `Float` that a table computes from other
numbers, such as `amount = cents * 0.01` or `rate = 0.1`, or a `min` or `max` of such
a `Float`, is a DECIMAL, as it is `numeric` in PostgreSQL: it follows the first row
beside an `Int`, a `Decimal` or another such `Float`, and is itself cast beside a
DOUBLE. One that the test computes in place, as in `cents * 0.01 == price`, takes
that cast only where an `any(...)` tests it with `==`, `!=` or an `in` or `not in` of
one value: MySQL can store the rows by it, also for `not (a != b)`, an equality to it.
A `nullif` has the type of its first value, which is cast to DOUBLE where it
reads a column and the second value is a `Float` field or computed from one. The
[`Float` keys](#mysql-float-keys) follow the same types.

An `in` or `not in` of one option and a chain whose two bounds are written
alike follow the same rows, since MySQL reads them as `=` or `<>`, and so does
`same_value` of two numbers or beside an `Any`. Every other comparison keeps one
test: one type, a number literal beside a `Decimal` field, a whole one beside an
`Int` or `Any` field, a time literal that the field's type holds, and `<`, `<=`,
`>` and `>=` beside no `Float`. So does one that MySQL answers from no key: the
condition of a conditional, an argument, or a comparison that is compared itself,
as in `1 if a == b else 0`; there only the cast beside a `Float` stays. The first
test still uses an index of either column. Beside a `Float`, MySQL can use only
an index of the `Float` column. PostgreSQL, SQLite and DuckDB lose no such test
and keep one. A MySQL project compares a `Date` with a `Timestamp` as above and
two exact numbers in [the type that holds both](#decimal-results), and
refuses any other comparison of two types with PIE-B1003
`comparison_types_not_admitted`.

Three things stay outside. An `Any` field that stores a DOUBLE is compared with
an `Int` or a `Decimal` as with an exact number, so a number beyond
9007199254740992 or of more than 15 digits may match wrongly or not at all:
declare such a field `Float`. A `sum` or `avg` of a `Float` that MySQL computes
as a DECIMAL is itself a DOUBLE there and `numeric` in PostgreSQL, so beyond
those digits the two totals differ before anything compares them. And MySQL
compares two `TIMESTAMP` columns as local times of the session, so where the
session's zone repeats an hour, as at the end of daylight saving time, the answer
depends on the index: run the SQL in a session with `time_zone = '+00:00'`, as
Pietto's own connections do, or store `DATETIME`.

An `in` or `not in` list tests `value == option` for each option, but its value
and options must have one type once aliases are expanded, except that `Decimal`
and `Int` mix as they do in a comparison: with `amount: Decimal(12, 2)` and `n: Int`, `amount in (1, 2)` and `n not in (amount, -3)`
check and emit as written (`"amount" IN (1, 2)` on PostgreSQL), and a `None`
option among them takes the `Decimal` type. A `Text` literal, or a `let` name
bound to one, takes the type of the first operand of an enum or of `Date`,
`Timestamp`, `UUID`, `Bytes` or `Json` where it compares with that operand
(see Comparisons): with `status: Status` of `enum Status: paid, shipped, open`,
`status in ("paid", "shipped")` and `born not in ("2020-01-01")` with a `Date`
field `born` check and emit as written (`"status" IN ('paid', 'shipped')`), and
`status in ("paid", "gone")` is PIE-S2105, as `status == "gone"` is.
Every other mix is PIE-S2105
(`expected same canonical membership operands`) even where the comparison is
accepted, such as `amount in (2.5)` or a `Float` field in `(1, 2)`. A `None`
option is typed only when the other operands have such a type. Otherwise the
list is PIE-S2105 when the value does not compare with another option (see
Comparisons), as `id in (1, "x", None)` with an `Int` field `id` is, and is
not refused for its types when it does, as `amount in (2.5, None)` is not. A
list with another operand of unknown type is not refused for its types. An
EXPLICIT_MODULES
project checks lists and `in` reads alike, and `emit-sql --project` and
`compile_query` emit a `Decimal` with an `Int` there as they emit
`amount == 1`.

A comparison with `None` is never true: SQL evaluates `x = NULL`, `x <> NULL`
and the ordering comparisons to NULL for every `x`. A comparison (`==`, `!=`,
`<`, `<=`, `>`, `>=`) whose operand is the null literal, or a `let` name bound
to it, is therefore PIE-S2105; write `x is None` for `x == None` and `x is not None` for `x != None` (with both operands null the message suggests neither).
The same applies to an inclusive comparison chain whose value or both bounds are null and to an
`in`/`not in` list whose value or every option is null. An inclusive comparison chain with one
null bound (never true, but false when the other bound fails), an `in` list
with a null among other options (it can still match), a comparison with an
operand that may be NULL at run time, and calls such as `coalesce(x, None)`
stay accepted. Such an inclusive chain is still a `Bool` whose other bound must be
comparable with the value: `None <= n <= "z"` is PIE-S2105, and
`n if flag else None <= n <= 1` is PIE-S2105 for its branches of two
types, and such an `in` list still needs a value that compares with its other
options: `n in (1, "x", None)` is PIE-S2105.
A `None` option written in an `in` or `not in` list that is otherwise accepted
reports the warning PIE-S2107 in every check mode, because it never matches: a
Python reader expects `status in ("open", None)` to find a None status, which
SQL never does. Write `status == "open" or status is None`; a `None` option
makes `not in` never true, so write `status != "open" and status is not None`.
The warning is reported at the list, once, where it is written (also in a
`def` body), in single files and LEGACY_FLAT projects.
In an EXPLICIT_MODULES project the WHERE of a relation with a
`let` binding of unknown type, such as `nothing = None`, or with an error in
a binding is checked as well, as in a single file (a read of a binding with
an error of its own is of unknown type), so `where x == nothing` is PIE-S2105
there too, except in a `select distinct` relation or one with QUALIFY, which
reports PIE-S2333 at the relation, or the binding's own error, instead. In
`having:` a comparison
with the null literal is PIE-S2327 (`Unsupported having expression form:
null literal`) in single-file checks and EXPLICIT_MODULES projects alike, at
the literal; any other `having:` predicate of unknown
type in a project relation with JOIN inputs makes the relation fail closed
with PIE-S2333. Single-file `check` types an authored QUALIFY and its selected
or hidden windows (see [QUALIFY](#qualify)).

`same_value(a, b)` is NULL-safe equality: a `Bool` that is never `None`.
It is True when both operands are `None` or both are equal values, and False
when only one of them is `None`, as Python's `a == b` is for `None`; `a == b`
in Pietto follows SQL instead, and is unknown when either operand is NULL.
The two operands compare exactly as for `==`: the same type families, a
`Text` literal beside a `Date`, `Timestamp`, `UUID`, `Bytes` or `Json` value,
or an enum label beside an enum value, and the same refusals (PIE-S2104
`Invalid argument types for function same_value: expected comparable
operands`). A `None` operand, also a `let` name bound to it or a `def`
argument that is one (reported at the `def` call), is refused with
``Invalid argument type for function same_value at position N: expected a
non-None value, got None; write `x is None` instead``: write `x is None` to
test for `None`.

```pietto
shape Member:
    id: Int
    ref: Text | None

shape Visit:
    id: Int
    member_ref: Text | None
    note: Text | None
    code: Text | None

source members: Member = postgres.table("members")

source visits: Visit = postgres.table("visits")

query matched_visits:
    from visits
    let m = members
    left join m on same_value(m.ref, visits.member_ref)
    where not same_value(visits.note, visits.code)
    select:
        visit_id = visits.id
        same_ref = same_value(visits.member_ref, m.ref)
```

PostgreSQL writes `(a IS NOT DISTINCT FROM b)`, or an equality in a JOIN `on`
(below), and MySQL `(a <=> b)`. A MySQL single file adds a second test or a cast
where [two numbers of different types or an `Any`](#mysql-comparisons-of-two-types)
are compared.
On MySQL a `Text` comparison follows the target's binary collation premise
`utf8mb4_0900_bin`; under another collation `'a'` and `'A'` would be the same
value. A JOIN `on` with `same_value` matches no key: NULL keys match each
other, so a unique key that admits `None` may match many rows, and an
aggregate over that JOIN is refused as for any other `on` that matches no key
of its target (PIE-S2381). Nor does `same_value` count as a WHERE test that
drops a LEFT JOIN's unmatched rows (PIE-S2383): it is True for an unmatched
row whose other operand is `None`.

In an EXPLICIT_MODULES project, `emit-sql --project` admits `same_value`
wherever it admits a built-in call: a select item, WHERE,
`let`, `qualify`, a JOIN `on` and the test of a group's rows, also after a JOIN, over the
operand pairs that `==` admits there. On PostgreSQL and MySQL, `Bool` operands support all six
comparisons and `same_value` when both represent Boolean values. False
sorts before True. Each ordinary comparison gives NULL for a NULL operand. `same_value` always gives a Boolean.
It emits a `Float` `same_value` exactly where it emits a `Float` `==`; MySQL
writes `<=>`. Both targets also emit a `same_value` value that is a GROUP BY key
(`let k = same_value(a, b)`, `group by k`) or a SELECT DISTINCT column, also one
that an earlier relation computes.

A JOIN `on` takes `same_value` wherever it takes `==`: over fields, literals
and computed values, alone or under `and`, `or` and `not`, in every kind of
JOIN and beside every other clause but one, in single files and in projects.
Only `==` on every field of a `unique(...)` shows that a row matches at most
one row of the other input, so an aggregate that needs this after the JOIN is
refused (PIE-S2381 in a single file, PIE-S2333 in a project) where the `on` has
`same_value` for such a field, even if neither field can be NULL. The `on`
of a FULL JOIN takes it as it takes `==`, between a field of each input
([MySQL project FULL JOIN](#mysql-project-full-join)). An
[asof JOIN](#backward-asof-join) does not: its `on` keeps the fixed form.

PostgreSQL hashes and merges a JOIN only on `=`. A `same_value` that is the
whole `on` or stands in it under `and`, and that compares a value of one input
with a value of the other, is therefore written with `=` there, with a constant
of the type in the place of NULL:

```sql
(("m0"."v" IS NULL) = ("m1"."v" IS NULL) AND COALESCE("m0"."v", 0) = COALESCE("m1"."v", 0))
```

Any other `same_value` stays `(x IS NOT DISTINCT FROM y)`: one under `or` or
`not`, and one whose operands do not read one input each. An `on` that has only
such tests runs as a nested loop.
Pietto promises no plan. In a single file, a `Text` field over a column of
another type, such as a PostgreSQL enum or `uuid`, fails on the server with
this form, which needs a value of the column's type; a JOIN on `==` reads such
a column.

MySQL writes `(x <=> y)` everywhere, and DuckDB and SQLite write
`IS NOT DISTINCT FROM`. Where a MySQL statement also compares two fields of
that type by `==`, `!=` or `in`, and one of these two can be NULL, each
`same_value` of two fields of the type is written
`(COALESCE(x) <=> y AND x <=> COALESCE(y))` (a single file writes
`COALESCE(x, x)`), also one in a select item, with a unary `+` before a field, or
of fields that can no longer be NULL after an `==`. MySQL 8.4 drops `x = y`
where it looks `y` up in an index by `x <=> y`, and then keeps a pair of NULLs,
or with batched key access pairs a NULL with a 0. Either column can still be
looked up in an index. An INNER JOIN does not make the operands of
`same_value` non-null, as it does those of `==`. After a LEFT JOIN
on `same_value`, `r.v is None` does not tell an unmatched row: a left row
whose `v` is `None` pairs with every right row whose `v` is `None`, so test
a non-null field of the right side instead.

A `Float` compares as Python floats do: `-0.0` and `0.0` match and each row
keeps its own bits. Where MySQL may keep `-0.0` and `0.0` apart, `same_value`
compares [the sums with zero](#mysql-float-equality), as `==` does, and then
needs no `COALESCE` beside an `==`. A query
header parameter is an operand as a literal is: `where same_value(a, k)`
keeps the rows where both are NULL when `k` is bound to None. A `having` condition admits no function call, so
`having same_value(c, 3)` is PIE-S2327 (`Unsupported having expression form:
function call`) in single files and projects alike, as any call there is.
Beside an untyped all-`None` value, as in `same_value(coalesce(None, None),
a)` or `same_value(n, a)` after `let n = coalesce(None, None)`, a project
relation without a JOIN input of its own completes as in a single file, its
output a never-`None` `Bool`, with a PIE-S2385 warning at that output;
project SQL refuses it (PIE-B1003 `expression_evidence_missing`), as it
refuses `coalesce(None, None) == a`. With a JOIN input of its own, the direct
form completes without the warning and is refused the same way, and the
`let` form still fails with the bare PIE-S2333, where a single file accepts
it.

`max(a, b)` and `min(a, b)` are the larger and the smaller of two values, as
Python's two-argument `max` and `min` are: the first value on a tie (as for
Python, which matters only for `Float` and `Decimal` values that are `==` but
written differently, such as `-0.0` and `0.0`), and `None` when either value is
`None`, where Python raises. They are checked and emitted as the conditional
`(b if a < b else a) if b is not None else b` (`>` for `min`), without the
`is not None` test when `b` is a literal, so SQL gets `CASE WHEN` and never
`GREATEST`/`LEAST`, which skip a NULL on PostgreSQL. The two values must
compare as for `<` and have one canonical type, or be `Decimal` and `Int`, as
`coalesce`'s values and a conditional's branches do (PIE-S2104 `Invalid argument types for function
max: expected same canonical comparable type`): `Int`, `Decimal`, `Float`,
`Text`, `Date`, `Timestamp`, `UUID` or `Bool` values of one type in a single
file, so `max(n, 1.5)` with an `Int` field is refused where
`max(Float(n), 1.5)` is not; a `None` argument, also a `let` name bound to it,
is refused (PIE-S2104 `Invalid argument type for function max at position 2:
expected a non-None value, got None`). The result is nullable when either
value is. They work in WHERE, inside larger expressions and in a `def` body; a
`None` that a def call passes to such a body is refused at the def call with
the same message. One argument is the aggregate `max(x)`/`min(x)`, unchanged.
For more values nest the calls, `max(a, max(b, c))`; each call writes its
values out again in its conditional, so a nest is bounded as a `def`'s
expansion is (PIE-S2399, more than 1000 expression nodes): five fields nested
in the second position, or seven in the first, fit. What it writes out counts
toward the [1,000,000 nodes](#expansion-limit) of a file or project. Three or more arguments
are PIE-S2309 with the nesting hint, and `greatest`/`least` are unknown
functions (PIE-S2103) whose hint names `max` and `min`. A file that declares a
`constraint`, `derive` or relationship template named `max` or `min` keeps the
two-argument call's earlier meaning (the aggregate's arity error, PIE-S2309);
a `def` of either name stays PIE-S2398. On MySQL, which has no boolean
type, the larger or smaller of two `Bool` values arrives as an integer column
holding 0, 1 or NULL, as every computed `Bool` (such as `a < b`) does there.

```pietto
shape Reading:
    id: Int
    low: Int
    high: Int | None
    label: Text
    taken: Timestamp
    checked: Timestamp | None

source readings: Reading = postgres.table("readings")

query bounded:
    from readings
    where max(low, high) > 10
    select:
        id
        top = max(low, high)
        floor = max(low, 0)
        first = min(label, "m")
        latest = max(taken, checked)
```

`top` is `Int | None` (None where `high` is); `floor` is an `Int`; `latest` is
a `Timestamp | None`.

The closed scalar surface has explicit signatures, and no argument is
converted to fit one, except for the always-null numeric D-12 rule described
above:

```text
lower(Text) -> Text
upper(Text) -> Text
trim(Text) -> Text
len(Text) -> Int
matches(Text, Text) -> Bool
substr(Text, Int, Int) -> Text
replace(Text, Text, Text) -> Text
lpad(Text, Int, Text) -> Text
concat(Text, Text, ...) -> Text
contains(Text, Text) -> Bool
starts_with(Text, Text) -> Bool
ends_with(Text, Text) -> Bool
coalesce(T, T, ...) -> T
nullif(T, T) -> T
same_value(T, T) -> Bool
abs(Int) -> Int
abs(Float) -> Float
abs(Decimal) -> Decimal
sign(Int | Decimal) -> Int
year(Date | Timestamp) -> Int
month(Date | Timestamp) -> Int
day(Date | Timestamp) -> Int
quarter(Date | Timestamp) -> Int
weekday(Date | Timestamp) -> Int
day_of_year(Date | Timestamp) -> Int
iso_year(Date | Timestamp) -> Int
iso_week(Date | Timestamp) -> Int
hour(Timestamp) -> Int
minute(Timestamp) -> Int
second(Timestamp) -> Int
microsecond(Timestamp) -> Int
date_of(Timestamp) -> Date
add_months(Date, Int) -> Date
add_months(Timestamp, Int) -> Timestamp
months_between(Date, Date) -> Int
months_between(Timestamp, Timestamp) -> Int
```

`sign` returns -1, 0 or 1 as an `Int`. D-12 also admits an always-null Float
numeric expression such as `sign(None + fl)`, which is a
nullable `Int`. PostgreSQL `sign` itself returns
`double precision` for an integer argument and `numeric` for a numeric one, so
PostgreSQL SQL casts the result: single-file `emit-sql` renders
`CAST(sign(x) AS bigint)` and project SQL `CAST(sign(x) AS pg_catalog.int8)`.
MySQL `SIGN` already returns an integer; single-file MySQL SQL renders
`SIGN(x)` and project SQL `CAST(SIGN(x) AS SIGNED)`.

`abs` picks its line by the argument's type and keeps the argument's
nullability; a `None` argument is read as a `Decimal`, an argument of unknown
type, such as a field of a source without a shape, makes it a number of
unknown type, as a quotient with a `Decimal` operand is (see above), so
`abs(t) * 2` and `abs(t) % 2` pass `check` there while `lower(abs(t))` is
PIE-S2104 (`got numeric`), and any other type, such as `Text`, is PIE-S2104
(`expected Int, Float or Decimal`). It emits
`abs(x)` on PostgreSQL and `ABS(x)` on MySQL, which return the argument's
type. Project SQL (`emit-sql --project`) proves an `Int` result as it proves
unary `-` (see Aggregates and grouping).

`concat` joins two or more `Text` values in order; an alias of `Text` is a
`Text` there, also one imported from another module. It is `None` when any
argument is `None`, so it is `Text | None` when an argument may be `None`, and
a `None` argument is read as a `Text`, as for `lower`. One argument (or none)
is PIE-S2104 (`Invalid arguments for function concat: expected at least 2,
got 1`), and a known argument of another type is PIE-S2104 at its position
(`Invalid argument type for function concat at position 2: expected Text,
got Int`, and `got numeric` for a number of unknown type such as
`amount / 2`); write `Text(n)` for an `Int`. Pietto has no `||` operator (its
parser hint reads ``Write `concat(a, b)` to join Text, or `or` for a
condition.``), and `+` does not join Text: `label + label` stays PIE-S2105,
whose message ends ``use `concat(...)` to join Text values`` beside a `Text`,
the null literal or a number of unknown type, ``use `concat(...)` with
`Text(n)` to join Text values`` beside an `Int`, and at `expected numeric
operands` beside a value of another type. `CONCAT(...)` and other spellings
are PIE-S2103 with the hint ``write `concat(...)` in lowercase``. None of
these hints applies where `concat` names a callable of the program's own (see
the constructor paragraph).

PostgreSQL SQL, in single files and projects, renders `(a || b || c)`, not
PostgreSQL `concat()`, which skips NULL arguments; in a single file an
argument whose type is not known to be `Text`, such as a field of a source
without a shape, is rendered `CAST(x AS text)`, since `||` of a `jsonb`, an
array or a `bytea` value is no text concatenation. Single-file MySQL SQL
renders `CONCAT(a, b, c)`. PostgreSQL project SQL (`emit-sql --project`)
gives the result the arguments' one Text profile and a width of the sum of
their widths (a `None` argument adds none, and a binding gives the width of a
parameter); it refuses `concat` of only `None` values (PIE-B1003
`call_signature_not_admitted`). MySQL projects also require a common
text profile and a known total width: a column of an earlier stage whose
width a parameter gives is PIE-B1004 `text_concat_result_bound_missing`. MySQL computes a CONCAT type from
physical widths and the bytes of a literal. Pietto casts the result to the
sum of the character bounds, using utf8mb4 and `utf8mb4_0900_bin`. A bound
of up to 16,383 characters is a `VARCHAR` and a longer one a `TEXT`, up to
16,777,216 characters, four bytes each of which fill MySQL's default
`max_allowed_packet` of 64 MiB; a longer `concat` is refused (PIE-B1003). The
execution route checks space for four bytes per character against the
server's packet limit before running the query. For SQL that you run yourself,
MySQL compares the bound with its limit: where `max_allowed_packet`, in bytes,
is smaller than the number of characters in the bound, the cast gives NULL for
every value, a short one too, with warning 1301 and no error. With a larger
limit only a text of more bytes than the limit gives NULL. Raise the limit, or
shorten an operand with `substr`, which lowers the bound. An `intersect` or
`except` over a text that can pass 16,383 characters is refused (PIE-B1003
`set_text_width_limit_exceeded`), and so is any set operation of one with a
text that MySQL stores as a `VARCHAR`, such as a column of that type or another
computed text of at most 16,383 characters (PIE-B1002
`set_column_storage_mismatch`); a `union` takes it beside a `TEXT` column or a
text literal. MySQL sorts long texts, columns and computed ones alike, only in a
`sort_buffer_size` several times their size: with the default 256 KiB an
`order by` or a window took texts of 20,000 bytes and ended with error 1038 at
30,000, which a route reports as PIE-R3003. Raise it for such texts.
For example, `concat(code, "雪", code)` with a 64-character code has a
129-character bound. The bound of a call that reads a `Text` query header
parameter comes with each binding, as for `replace`.
Single-file `explain` types each `concat`; `explain --project` lists the
column types that `check --project` computes, in a package-root project too.

`lpad(s, width, fill)` pads `s` on the left with `fill` until it has `width`
characters, and never shortens it: a `s` of `width` characters or more, and
any `s` beside a width of 0 or less, is `s` itself, as Python's
`s.rjust(width, fill)` gives, where SQL `LPAD` cuts a longer value (and MySQL
`LPAD` gives NULL for a negative width). `fill` is one character: a `Text`
literal written in the call, such as `"0"` or `" "`, or a query header
parameter; there is no default. It is `None` when `s` or `width` is `None`, so it is `Text | None` when either may
be `None`, and a `None` `s` is read as a `Text`. A call with two arguments is
PIE-S2104 `Invalid arguments for function lpad: expected 3, got 2; fill must be
a one-character Text literal, such as "0"`, and a fill that is neither a
one-character `Text` literal written in the call nor a parameter (a field, a
`let` name, `None`, `""`, `"00"`) is PIE-S2104 `Invalid arguments for function lpad: fill
must be a one-character Text literal, such as "0"`. An unknown `rjust` call, in
any letter case, and Python's method form `code.rjust(5, "0")` are PIE-S2103
with the hint ``write `lpad(s, width, fill)`, which pads like Python
`str.rjust` and never truncates``.

PostgreSQL SQL is `CASE WHEN length(s) >= width THEN s ELSE lpad(s, CAST(width
AS integer), 'f') END` (project SQL: `(CASE WHEN length(s) >= width THEN s ELSE
lpad(s, CAST(width AS pg_catalog.int4), 'f') END)`), and single-file MySQL SQL
is `CASE WHEN CHAR_LENGTH(s) >= width THEN s ELSE LPAD(s, width, 'f') END`; `s`
and `width` are written more than once. In a single file, PostgreSQL
emission refuses a width written as an integer literal outside the signed
32-bit range, also under unary signs or read through a `let:` name, as it
refuses such a `substr` index (PostgreSQL folds the cast when it plans the
statement and fails where Python would give `s` for a negative width), and
`check` warns PIE-S2385 `this lpad width is outside PostgreSQL's 32-bit
integer range`; another width outside that range may raise a PostgreSQL
error, never another value. A CASE, `coalesce` or `nullif` of only `None`
values as the width, or as an `add_months` argument, is PIE-S2385
`PostgreSQL types a CASE, coalesce or nullif of only None values as text,
which function lpad does not take` (`... add_months does not take`), and
PostgreSQL emission refuses it.
PostgreSQL project SQL gives the result the text's profile and a width of the
larger of the text's width and the width's upper bound. A width whose proven
range leaves the signed 32-bit range, such as an `Int` field stored as
`bigint`, stands behind a guard, `lpad(s, CASE WHEN width BETWEEN 0 AND
268435454 THEN CAST(width AS pg_catalog.int4) WHEN length(s) < width THEN
<failure> END, 'f')`: 268,435,454 characters are the most that `lpad` gives in
a UTF8 database, and a larger width beside a shorter text fails the statement,
which `execute()` reports as PIE-R3003 with the detail
`lpad_result_limit_exceeded` ([errors](execution.md#errors)). A `None` text or
width gives `None` there too. It refuses a width with no value in the signed
32-bit range, such as `3000000000` (PIE-B1002
`lpad_width_out_of_range`), a text or width with no proven bound, a
`None` width included (PIE-B1004 `lpad_result_bound_missing`), and a `None`
text (PIE-B1003 `call_signature_not_admitted`).
MySQL project SQL takes the same texts, and widths that are proven in the signed
32-bit range, and refuses with the same words; any other width, such as an `Int`
field stored as `BIGINT`, is `lpad_width_out_of_range` there, also where a header
parameter is added to it, as in `lpad(s, n + w, "0")`: no value of `w` brings that
width into the range. It writes the form
of a single file. A computed text or width, such as `lower(s)`
or another `lpad`, becomes a column of a derived table, so that MySQL computes
it once:

```sql
(SELECT CASE WHEN CHAR_LENGTH(`pad`.`text`) >= 5 THEN `pad`.`text`
 ELSE LPAD(`pad`.`text`, 5, '0') END FROM (SELECT LOWER(s) AS `text`) AS `pad`)
```

Each such call adds two levels to the
[64 SELECTs](#statements-too-large-for-the-server) that a MySQL statement
nests, and MySQL stores a relation with one in an output
([MySQL relations that a statement reads twice](#mysql-relations-that-a-statement-reads-twice)).
Name the calculated value in a row `let` first, `let low = lower(s)`, to avoid both.
A single file repeats the text in place. The
surrounding WHERE, ORDER BY, JOIN, DISTINCT, window or LIMIT follows its own
rules.

MySQL's `LPAD` gives NULL, with a warning only, for a result that may take more
than `max_allowed_packet` at four bytes a character: from 16,777,217 characters
at the default of 64 MiB, and from 257 at the least setting. Unless the width
is a literal of at most 256 in a single file, or has that proven bound in a
project (a computed width only without a header parameter), both modes
therefore write `LPAD(s, width, 'f')` as
`COALESCE(LPAD(s, width, 'f'), CASE WHEN s IS NOT NULL AND width IS NOT NULL
THEN CAST(9223372036854775807 AS SIGNED) + CAST(6 AS SIGNED) END)`. The
statement then fails with error 1690 in place of the lost text, which
`mysql_rows` reports with the detail
[`lpad_result_limit_exceeded`](execution.md#errors). PostgreSQL gives the text,
up to a limit of its own near 268 million characters. Which rows a database
computes depends on its plan, so a width in a row that a later condition drops
can fail the statement on one database and not on the other. On MySQL
[a filter](#filtered-values) before the condition that reads the text keeps such a
row out. As the key of an
ORDER BY or a window, a text of 130,000 bytes
also overflows MySQL's default `sort_buffer_size` with error 1038 until that is
raised.

A MySQL project result that may pass 16,383 characters, the most that a
`VARCHAR` holds, is a `TEXT` value. An `intersect` or `except` refuses it, and
`lower`, `upper`, `replace` and `concat` refuse a text or result that may pass
16,777,216 characters, such as an `lpad` to an `INT` field, since a route compares
the bound of their results with the server's packet;
`substr(lpad(s, width, "0"), 1, 100)` gives them a shorter one.

`add_months(d, n)` moves the `Date` `d` by `n` whole months, back for a
negative `n`. When the day does not exist in the month reached, it is that
month's last day, and a last day does not stay one: `add_months(d, 1)` is
2024-02-29 for 2024-01-31 and 2024-03-29 for 2024-02-29. It is `None` when `d`
or `n` is `None`; a `None` `d` is read as a `Date`. A `Timestamp` `t` moves
the same way and keeps its time of day: `add_months(t, n)` is a `Timestamp`,
which `check` admits and no target emits yet (see the calendar parts below).
Any other first argument is PIE-S2104 `Invalid argument type for function
add_months at position 1: expected Date or Timestamp, got Int`.

A result outside Pietto's dates, before 1000-01-01 or after 9999-12-31, fails
the statement on PostgreSQL, MySQL and DuckDB: `add_months(d, 1)` does for
9999-12-15. `execute()` reports PIE-R3003 with the detail `date_out_of_range`
([errors](execution.md#errors)).

<a id="dates-out-of-range"></a>A row with such a date must not reach the call.
Where `add_months` stands in `select`, `order by` or a window, a `where` of the
same relation or of an earlier one keeps the row from it:
`where year(due) < 9999`. Where it stands in a `where` itself, a second
condition does not, since the database chooses which one it tests first. A later
`where` or `on` that reads the shifted column counts as a `where` that holds the
call:

| The other condition | PostgreSQL | MySQL | DuckDB |
| --- | --- | --- | --- |
| A comparison of the row's own fields, before the `add_months` in the same `where` | holds | holds | holds |
| The same after the `add_months` | holds | fails | holds |
| A comparison in an earlier table, also in the one that selects the shifted column | holds | holds | holds |
| `any(...)` or `in` a relation, in the same `where` | fails | fails | fails |
| `any(...)` or `in` a relation, in an earlier table | fails | fails | holds |

On MySQL the first row fails where a JOIN compares the tested field with a column of
another table, which MySQL then tests in its place. These are the plans of small tables
on the qualified servers, and no database promises one of them, but for the third row on
MySQL, where
[the SQL](#filtered-values) keeps such a row from the call under every plan. A
conditional around the comparison holds on every one:

```pietto
shape Invoice:
    id: Int
    due: Date
    limit_on: Date

source invoices: Invoice = postgres.table("invoices")

query late:
    from invoices
    where (add_months(due, 1) < limit_on) if year(due) < 9999 else False
    select id
```

Over a DuckDB source, a query that reads the source itself and has no `let`, as
this one, refuses the conditional and `year(due) < 9999` (PIE-B1003
`filter_predicate_not_admitted`). Put a table between them that selects the
source's fields, or write `where due < "9999-01-01"` for a shift in `select`, which
such a query admits and PostgreSQL and MySQL projects refuse. A `let` makes the
query compile, but do not name the shifted date in it: DuckDB can compute a `let`
for every row before the `where`, and then the conditional does not hold.

A row beyond a `limit` can reach the call too, since a database may compute the
column for more rows than it returns. DuckDB shifts the date of every row before it
sorts them. PostgreSQL and MySQL do so for a `select distinct`, PostgreSQL for a
table that the statement reads twice, and MySQL for an `order by` on a joined
table's column. Each worker of a parallel PostgreSQL plan shifts as many rows as the
`limit`. Sort and take the rows in one table and shift in the next, which holds
on all three:

```pietto
shape Invoice:
    id: Int
    due: Date

source invoices: Invoice = postgres.table("invoices")

table earliest:
    from invoices
    select id, due
    order by due, id
    limit 3

query reminders:
    from earliest
    select id, again = add_months(due, 1)
```

PostgreSQL and DuckDB have later dates and MySQL gives NULL, so the SQL checks
the range itself. The two servers write a table's columns into each read of
them, so the check reads `d` once, and a chain of tables or `let`s that each
move the date before grows by one check a step. PostgreSQL SQL is

```sql
(CAST(NULLIF(COALESCE(NULLIF(NULLIF(GREATEST(LEAST(COALESCE(
    d + make_interval(years => 8000, months =>
        CASE WHEN n NOT BETWEEN -108000 AND 108000 THEN 1200000 ELSE CAST(n AS integer) END),
    TIMESTAMP '9000-01-01 12:00:00'),
    TIMESTAMP '18000-01-01'), TIMESTAMP '8999-12-31'),
    TIMESTAMP '18000-01-01'), TIMESTAMP '8999-12-31'),
    CAST((SELECT 'Pietto Date out of range: the result is outside 1000-01-01 to 9999-12-31; filter the rows first') || '' AS timestamp)),
    TIMESTAMP '9000-01-01 12:00:00') AS date) - 2921940)
```

on one line. The date is computed 8000 years (2,921,940 days) later, where
PostgreSQL has every month that the call can reach. A result outside the range
becomes one of the two days next to it, which `NULLIF` removes, and `COALESCE`
puts the failing cast in its place, with SQLSTATE 22007; a noon stands for NULL
meanwhile. The `|| ''` makes the value one that PostgreSQL computes after the
sort of a LIMIT. Project SQL writes `pg_catalog.int4`. MySQL SQL is

```sql
DATE_ADD(DATE_SUB(before, INTERVAL 9223372036854775801 + (DATEDIFF(before,
    DATE_ADD(last, INTERVAL 9223372036854775801 + (DATEDIFF(d, last) + 6) - 9223372036854775807 DAY)
    ) + 7) - 9223372036854775807 - 1 DAY), INTERVAL n MONTH)
```

on one line, where `last`, the last date that `n` months keep in the range, is
`DATE_SUB(DATE '9999-12-31', INTERVAL LEAST(GREATEST(n, 0), 108000) MONTH)` and
`before`, the day before the first, is
`DATE_SUB(DATE '0999-12-31', INTERVAL GREATEST(LEAST(n, 0), -108000) MONTH)`.
The first sum of a date after `last`, or the second of one before the first,
is more than a BIGINT holds: error 1690. Project SQL keeps the `Date` carrier.
A nullable date or month offset propagates NULL.
A literal `None` in place of a typed offset is refused (PIE-B1003).

The calendar parts read a `Date` or a `Timestamp` as Python does:
`quarter(x)` is 1 to 4, `weekday(x)` Monday 0 to Sunday 6 (Python
`weekday()`), `day_of_year(x)` 1 to 366, and `iso_year(x)` and `iso_week(x)`
the year and week of Python `isocalendar()`: ISO weeks start on a Monday and
week 1 holds the year's first Thursday, so `iso_year` differs from `year` in a
few days around New Year (2024-12-30 is ISO week 1 of 2025). `second(t)` is
the whole seconds 0 to 59 of a `Timestamp` and `microsecond(t)` its fraction
alone, 0 to 999999 (Python `second` and `microsecond`). Each is an `Int`,
`None` when its argument is. `months_between(a, b)` of two `Date` or two
`Timestamp` values is the largest whole `n` for which `add_months(a, n) <= b`,
negative when `b` is before `a`: 1 from 2024-01-31 to 2024-02-29, and 0 from
`2024-01-31 10:00:00` to `2024-02-29 09:59:59.999999`. Another argument type is
PIE-S2104 (`Invalid argument type for function quarter at position 1:
expected Date or Timestamp, got Int`, `... second ... expected Timestamp, got
Date`), and so is a `Date` beside a `Timestamp` (`Invalid arguments for
function months_between: expected two Dates or two Timestamps, got Date and
Timestamp; date_of(ts) gives a Timestamp's Date`). A part's SQL or pandas
spelling is PIE-S2103 with a hint, which is also the JSON `suggestion`, that
names the Pietto part and how to count as that spelling does: `dayofweek`,
`day_of_week`, `dow` and `isodow` name `weekday(x)` (MySQL `DAYOFWEEK` is
`(weekday(x) + 1) % 7 + 1`, PostgreSQL `dow` `(weekday(x) + 1) % 7` and
`isodow` `weekday(x) + 1`), `weekofyear` and `week` name `iso_week(x)`, and
`dayofyear` and `doy` name `day_of_year(x)`.

`check` admits these calls, `add_months` of a `Timestamp` and the `quarter`,
`week` and `second` units of `date_trunc` in single files and projects, and
the editor reports and completes them as `check` does; no target emits them
yet. Single-file `emit-sql` refuses them (PIE-B1000: `Unsupported PostgreSQL
function call: quarter`, `PostgreSQL function add_months has an invalid typed
shape`, `... date_trunc unit is unsupported`, the MySQL texts alike, and
`SQLite single-file SQL has no function weekday yet`), and project `emit-sql`
blocks them with PIE-B1003, whose detail is that of their position: as a
SELECT item or in a JOIN `on` `call_signature_not_admitted` or, for a unit,
`date_trunc_unit_not_admitted` on PostgreSQL and MySQL,
`select_expression_not_admitted` on DuckDB and `expression_not_admitted`
on SQLite, and elsewhere the detail that position gives, such as
`filter_predicate_not_admitted` in a DuckDB WHERE, `order_key_not_admitted` in
a SQLite ORDER BY, or `order_expression_not_admitted` in the ORDER BY of
PostgreSQL and MySQL.

A `def lpad` or `def add_months` is PIE-S2398 with a suggestion to rename it
(see the def section), and a `constraint` or `derive` of either name no longer
makes a call of that name PIE-S2103: the call means the built-in. A def named
`second`, `microsecond`, `quarter`, `weekday`, `day_of_year`, `iso_year`,
`iso_week` or `months_between` is PIE-S2398 with a rename suggestion too.

`now()` takes no argument and is a `Timestamp` that is never None: the start
of the running SQL statement in UTC, without a time zone, with microseconds.
All `now()` reads of one statement are one value, whichever rows and clauses
read it; each new execution of the SQL reads a new value (an R2 generation is
one execution; see below). The session time
zone does not change it: PostgreSQL SQL converts the statement start to UTC
itself (`statement_timestamp() AT TIME ZONE 'UTC'`, not PostgreSQL `now()`,
which is the transaction start), and MySQL SQL is
`UTC_TIMESTAMP(6)`, so SQL that `emit-sql` prints gives the UTC value in any
session, and Pietto's own PostgreSQL and MySQL connections run in UTC anyway
(`timezone=UTC`, `time_zone='+00:00'`). `date_of(now())` is the UTC date. A
column that stores local time differs from `now()` by the local offset. MySQL
project SQL emits `UTC_TIMESTAMP(6)`, and `DATE(UTC_TIMESTAMP(6))` for
`date_of(now())`, in SELECT expressions and WHERE predicates. The same
statement clock applies when a timestamp is compared or passed to a
function such as `hour(now())`.
`now()` is evaluated when the SQL runs (an R2 generation reads one recorded
value; see below), never when Pietto checks, emits, explains, compiles or
loads it: emitted SQL, compiled bundles and golden fixtures hold the
expression, never a value. A saved result keeps the values of the run that
saved it, so a replay or a verified export shows those values and does not
read `now()` again. `relay_live` runs one statement, as `save` does, so the
rows its sink receives hold one `now()` value. An R2 generation is one
statement for `now()`, although R2 reads it in pages and `recover` reads it
again: `save_recoverable` reads the server's UTC statement time once, in its
own transaction before its first page, and records it with the generation;
every page of that attempt and of each later `recover` reads that recorded
value, however much later it runs. `recover` reads its data in its own later
snapshot while `now()` keeps the recorded value. On PostgreSQL, R2 reads
`now()` as the whole value of a SELECT item and as a side of a comparison, in
a SELECT item or in a WHERE built with `and` and `or`, in any stage. When
`save_recoverable` and `recover` prepare a query that reads `now()`, they
check its SQL and refuse one that R2 does not read, such as one with
`date_of(now())`, `coalesce(t, now())`, `t <= now() <= u` or
`now() in (t, u)`, before any workspace or connection (PIE-R1004
`recovery_statement_time_not_admitted`; `recover` makes this check when its
restated
values and parameters bind). On MySQL, `save_recoverable` and `recover`
refuse a query that reads `now()` with PIE-R1004
`recovery_statement_time_not_admitted` before any workspace or connection.
Selected as an output, `now()` has the civil
meaning of a `Timestamp` source field (see
[Timestamp and UUID source meaning](#timestamp-and-uuid-source-meaning)),
which the statement's UTC start always has, beside `Timestamp` source fields
or without any: as a SELECT item whose whole value is the call, also as a
`def` argument and in a collected `let`, and in a column that another
relation selected from it, which keeps that meaning wherever a source
field's is kept, such as through `max`, whose result admits NULL. `execute()`
and `save()` run such a query, and the column's Arrow type is
`timestamp[us]`. An admitted `date_trunc` keeps the timestamp meaning of
its input, including `now()`. Another expression over `now()`, such as
`coalesce(now(), t)`, has no meaning that a result can carry, as for a
`Timestamp` field: `execute()`, `save`, `save_recoverable` and `relay_live`
refuse it when they prepare the result, before any workspace or connection
(PIE-R1004 `QUERY_NOT_EXECUTABLE`, detail `parameter_output_not_admitted`, or
`field_meaning_missing` in a collected `let` beside a `Timestamp` or `UUID`
source field).

`now()` is admitted only in a SELECT item, outside a window, and in a WHERE
(PIE-S2387 elsewhere, with a specific hint for a GROUP BY key, an ORDER BY
key, a JOIN `on` and a field `derive`). A `let` or SELECT item that a GROUP BY
or ORDER BY of its own body names is that key, so `select: t = now()` with
`order by t` is refused like `order by now()`. The refusal reads where the
call is written: a `let` that only another `let` reads gets the generic text
even when that other `let` is a GROUP BY key, and a key that reads a column
another relation selected from `now()` (`table b: from a` / `group by t`) is
accepted, as a column whose value is the same in every row. Pietto has no
column default; a field `derive`, the per-row stored value, refuses `now()`,
and a window function's default argument (`lag(x, 1, now())`) is a window
argument, which gets the generic refusal. A `def` body cannot read `now()`,
but a `def` call can take it as an argument in those positions: the parameter
written twice is still one value. A call with arguments, `now(x)`, is not the
builtin: it is a file's own `relationship now(row: Row)` (which keeps its
meaning in every position) or PIE-S2104. A top-level constant's value cannot
be `now()` (PIE-S2387, the generic text).

In a single file the existing SELECT limits stand: a grouped query cannot
select a computed expression, so `t = now()` beside `group by k` is PIE-S2319
(`Grouped scalar projection expressions are not supported yet; ...`, which
names a later query without `group by`), and an aggregate takes a direct
field, so `max(now())` is PIE-S2315.

`coalesce` requires at least two same-canonical-type arguments, among which
`Decimal` and `Int` count as one type and give a `Decimal`
([Decimal results](#decimal-results)). D-12 permits
an always-null numeric argument of another numeric type;
the remaining operands still follow this rule, and the result uses the widest
numeric type as described above. Beside an argument of unknown type its
arguments of known type must still compare with each other (see Comparisons),
as SQL has no common type for them otherwise:
over a source without a shape `coalesce(t, 1, "x")` is PIE-S2104, while
`coalesce(t, 1, 2.5)` is not refused.
`nullif` requires exactly two. MySQL does not compute the second one where the
first is NULL and PostgreSQL does, so a second argument that fails there, as
`b + 1` in `nullif(a, b + 1)` may, fails the statement on PostgreSQL only.
`substr` is one-based and requires a
statically admitted positive start and nonnegative count, each an `Int`
literal written in the call (a `let` name bound to one is PIE-S2104 too,
also in a `def` argument).
PostgreSQL additionally requires each
static `substr` index to fit its signed `int32` argument range. An unshadowed
`Float(value)` and `Text(value)` are scalar conversions: each accepts `Int` after alias
expansion and preserves the operand's nullability. `Float` may lose binary64
precision; `Text` produces the Int's exact signed-decimal text. A known operand
of another type, including `Float`, and the null literal are PIE-S2105. An
operand of unknown type stays unknown; an error in that operand is reported
without an additional conversion error. An unsupported `Float` conversion
reports `Invalid cast from SOURCE to Float: only Int-to-Float conversion is
supported`, and one of a `Decimal` `no conversion from Decimal exists`; an
unsupported `Text` conversion reports the corresponding Int-to-Text wording. No other
primitive conversion is introduced. A constructor call with other than one
argument is PIE-S2104 (`Invalid arguments for constructor Float: expected 1,
got N` or `Invalid arguments for constructor Text: expected 1, got N`). A local
`def Float`, `def Text` or `def concat` takes precedence regardless of its
declaration order or arity; a same-named `constraint`, `derive` or
relationship template also keeps its existing meaning, in the file's queries
and in its `def` bodies alike. In such a file a `concat` call that no
relationship call binds is PIE-S2103 with its earlier message: ``Unknown
function: concat; concat is a derive, which cannot be called; write a `def`
instead`` beside a `derive` (`concat is a constraint` beside a
`constraint`), and `Unknown function: concat; string concatenation is not
supported yet` beside a relationship template. In a schema_version = 1
project, whose files are one namespace, such a callable of any file keeps
that meaning in all its files. There, and in a file that declares such a
callable, the `||`, `+` and `CONCAT(...)` messages keep their earlier text,
which does not point to `concat(...)`: ``String concatenation with `||` is
not supported yet.``, `+` of a `Text` ending `expected numeric operands;
string concatenation is not supported yet` beside any operand, and
`CONCAT(...)` with the hint `string concatenation is not supported yet`. A
callable that only another module declares leaves the builtin in place, as it
leaves `Float`. Qualified calls are not constructors.

PostgreSQL and MySQL support `date_trunc(unit, value)` and
`round(value[, digits])` in both single-file and project SQL.
`round` accepts a Decimal value and an optional
static Int `digits` from -30 through 30 after `let` expansion. A Float value is
accepted only with integer rounding. A tie rounds half away from zero, for a
Float and a Decimal alike, as PostgreSQL rounds a `numeric`: `round(2.5)` is 3
and `round(-2.5)` is -3. This differs from Python, whose `round` takes a tie
to the even neighbour: `round(2.5) == 2`, also for a `Decimal` under the
default context.
`date_trunc` accepts `year`, `quarter`, `month`, `week` (the ISO week, from its
Monday) or `day` for Date values, and additionally `hour`, `minute` or
`second` for Timestamp values; `check` admits `quarter`, `week` and `second`,
which no target emits yet (see the calendar parts above). These calls
preserve the operand's nullability.
A rounded `Decimal` has the type of [Decimal results](#decimal-results):
`round(price, 1)` on `Decimal(9, 2)` yields `Decimal(9, 1)`, which leaves room
for a carry to the next integer digit, and `round(price, 4)` yields
`Decimal(11, 4)`, with zeros after the stored places. SQL converts it to that
type.
MySQL's ROUND of a DOUBLE follows the C library and may round a tie to even,
so MySQL SQL rounds a Float as PostgreSQL SQL does, from its
integer part: `CASE WHEN ABS(x - TRUNCATE(x, 0)) >= 0.5 THEN TRUNCATE(x, 0) +
CASE WHEN x < 0 THEN -1.0 ELSE 1.0 END ELSE TRUNCATE(x, 0) END`, which is
exact. MySQL project SQL accepts a Float field, a literal with at most one
leading sign, and a computed Float such as `round(coalesce(x, y))` or
`round(x / y)`. The literal in `round(-2.5)` stays inline under either
literal policy. Because the formula writes the operand five times, an operand
that holds a read of another relation, or a computed `round` call inside
another, is refused (PIE-B1003). Both targets must round the same
value, so single-file
MySQL refuses (PIE-B1000) a
Float `+`, `-`, `*` or `/` without a DOUBLE operand anywhere in the argument.
A DOUBLE is a Float column, an Int-to-Float cast, an `avg` of an Int,
`percent_rank`, `cume_dist`, or a value computed from one, such as `ratio * 2`.
PostgreSQL computes other Float arithmetic exactly as `numeric`, and MySQL as
a DECIMAL with a smaller division scale, or as a DOUBLE beside an exponent
literal: with an Int `amount` of 0, `round(amount + 0.5 - 0.00000000000000001)`
is 0 on PostgreSQL, and MySQL, which reads `1e-17` as a DOUBLE, would get 1.
It also refuses a read of a Float relation output, such as a CTE column,
unless that output is such a DOUBLE: PostgreSQL holds
`v = 0.5 - 0.00000000000000001` as `numeric`. MySQL has no `date_trunc`;
single-file MySQL SQL builds the start of the unit from the
value's parts. For a Date `x` it writes
`DATE_SUB(x, INTERVAL (DAYOFYEAR(x) - 1) DAY)` for a year,
`DATE_SUB(x, INTERVAL (DAYOFMONTH(x) - 1) DAY)` for a month and `x` for a day.
For a Timestamp `x` it writes the same year or month form over `DATE(x)`, or
`DATE(x)` for a day, inside `TIMESTAMP(...)`, and
`TIMESTAMP(DATE(x), MAKETIME(HOUR(x), 0, 0))` for an hour or
`TIMESTAMP(DATE(x), MAKETIME(HOUR(x), MINUTE(x), 0))` for a minute, and
wraps every one of these Timestamp forms in `CAST(... AS DATETIME(6))`: a
Timestamp field is a `DATETIME(6)` on MySQL, and `TIMESTAMP(...)` alone has
no fractional seconds digits. Every
lower part is zero, as PostgreSQL `date_trunc` on a timestamp without time
zone gives, also in a year below 100, which MySQL's `MAKEDATE` would read as
two digits. It assumes a Date is a valid calendar date, without
MySQL's zero day or month. Each unit but `day` writes `x` more than once, so
single-file MySQL refuses (PIE-B1000) such a `date_trunc` whose value holds
another `date_trunc`, whose SQL would grow exponentially with nesting.

MySQL project SQL renders each operand once. It matches the static unit
against the unit verified during compilation, formats only the
retained calendar parts with `DATE_FORMAT`, and casts the result to `DATE`
or `DATETIME(6)`. For example, truncating `2024-02-29 23:59:59.999999` to a
minute yields `2024-02-29 23:59:00.000000`. Calls may nest.

MySQL types `NULLIF` of two `DATETIME` or two `DATE` values as a `VARCHAR`
and, in some places where it needs a temporal value, reads it as a number:
a `DATETIME` rounded to the second in `HOUR(...)`, `DATE(...)` or a
comparison with a field, and a `DATE` of the years 1 to 99, such as
`0024-06-06`, as the number 240606, a date of the year 2024, in `YEAR(...)`,
a comparison with a field and the parts of a `date_trunc` or an
`add_months`, and one of the years 100 to 999 as no date in the last two.
So MySQL SQL, in a single file and in a project, writes a `nullif` of
`Timestamp` values as `CAST(CAST(NULLIF(a, b) AS CHAR) AS DATETIME(6))`
and one of `Date` values as `CAST(CAST(NULLIF(a, b) AS CHAR) AS DATE)`: the
text is exact, while a `CAST` of the `NULLIF` itself would read it as a
number too.

MySQL 8.4 computes a constant expression once, and in a condition the `IS NULL`
of a `NULLIF` takes a first value so computed for NULL when the second is a
number of another MySQL type. A single file therefore writes a `nullif` whose
first value is a number computed from constants, such as `-1.5` or `len("ab")`,
as `COALESCE(NULLIF(a, b))`, which is the same value. A project needs no such
form, as it casts both values to one type. MySQL
[merges a table](#relations-of-a-file-on-mysql) without groups, a limit or
windows into the query that reads it, so its column `k = -1.5` is such a
constant there too, also through further tables and in an `any`: `nullif(k, x)`
gets the form, and so does `nullif(k + 1.0, x)`, also for `k = 1.5`. An `any` that
reads no other column of the query is computed once as well, so
`nullif(k if any(r.id == 3 for r in rates) else 2.5, x)` gets the form too.

`in`/`not in`, `not`,
conditional expressions, `like`/`not like` with `ESCAPE '!'`, and inclusive comparison chains
retain their ordinary SQL NULL behavior. In a single file, a nonempty `not in` list
without a `None` option whose value reads a field whose type is `| None`, directly or
through arithmetic, is a PIE-S2384 warning in every check mode, as it is never True
when that value is None while Python's `None not in (...)` is: write
`status not in ("closed",) or status is None` to accept None, or
`status is not None and status not in ("closed",)` to reject it, and either
test silences the warning, as a top-level `where status is not None` does for
every clause of the relation. In a pattern `!` escapes the next
character, so `!!` matches a literal `!`; a literal pattern, or a `let` name
bound to one, that ends in an unpaired `!` is PIE-S2105. A pattern read from a
field or a parameter is not checked: one that ends in an unpaired `!` fails the
statement on PostgreSQL and DuckDB only if some text matches up to that `!`, and
is false without an error for any other text; MySQL takes that `!` as itself.

`lower` and `upper` map letters as the target does. In a PostgreSQL project the
collation decides: under `C`, which project SQL also writes after a literal or
a parameter, only ASCII letters change, as on SQLite, so `lower("É")` stays
`É`; a column with the database's `default` collation follows that collation
([contract](project-package.md#writing-a-contract-for-an-existing-database)).
MySQL and DuckDB map other letters too, each by its own table.

MySQL's own `LOWER` and `UPPER` write each changed letter over the text that
they read. Under a `utf8mb4_0900` collation, the server's default, or a
`unicode_520` one, a letter whose pair is longer in UTF-8 therefore ends the
text, without a warning: `LOWER('ȺBC')` is `ⱥ`, and `LOWER('Ⱥ')` is empty. `Ⱥ`
and `Ⱦ` do that to `LOWER`, and 17 letters to `UPPER` (8 of them under
`unicode_520`), among them the phonetic `ɐ`, `ɑ`, `ɡ` and `ɪ`. Pietto's MySQL
SQL returns the whole text, with MySQL's own pair of every letter. It writes the
bare function only where the value cannot hold such a letter: a literal without
one, an `Int` written as `Text`, and a text from the same function, in a single
file only where no other text that may bring its own collation is joined to it.
Elsewhere:

- a project replaces those letters by their pairs first,
  `LOWER(REPLACE(REPLACE(value, ...), ...))`, and for `upper` of a column does
  so only where `UPPER` returned fewer characters than it read,
  `CASE WHEN CHAR_LENGTH(UPPER(value)) < CHAR_LENGTH(value) THEN ... ELSE
  UPPER(CAST(value AS CHAR ...) COLLATE ...) END`;
- a single file, whose columns may have any character set and collation, uses
  that `CASE` for both functions. Its first branch asks the server's function
  itself for the pairs, so it follows the column's collation, and its last one
  is `UPPER(REVERSE(REVERSE(value)))`.

In a statement with a LEFT, RIGHT or FULL JOIN an `IF` with the same values stands
in place of that `CASE` ([why](#filtered-values)).

That `CAST` and that double `REVERSE` change no letter: they make a copy. Once
MySQL has merged a relation into its reader, every read of a computed column
shares one text, and `UPPER(y)` writes over it, so that over
`y = concat(name, "x")` MySQL finds `UPPER(y) = y` true for every row. A project
also writes the copy where it needs no other branch, for a column that is a
constant text.

A functional index on `(LOWER(email))` therefore no longer serves
`lower(email) == "a@b.c"`; an index on the expression that Pietto writes does, in
the statements that write that expression.
MySQL has no such index for `upper` in a single file, where the expression is a
`LONGTEXT` (error 3757).

The server's `max_allowed_packet`, 64 MiB by default, still limits a text that
holds such a letter. In a single file, `lower` fails where its result is longer
than that, and `upper` where the text is longer than an eighth of it, 8,388,608
characters by default: with error 1411 and a message such as `Pietto: upper() of
a text too long for max_allowed_packet`. In a project the result is NULL where a
replaced text is longer than the limit, as for `replace`; the execution route
checks the limit before it runs the query.

`replace(text, search, replacement)` is `None` when any argument is `None`. An
empty `search` leaves the text as it is. SQLite's `REPLACE` would return that
text beside a `None` replacement too, so SQLite SQL tests such a replacement.

MySQL types a `REPLACE` that can add characters too short: by those it adds
alone, or by the text alone where the search is as wide as the replacement. A
stored intermediate table (`GROUP BY`, `DISTINCT`, a set operation, a window, a
`LIMIT` below) then cuts the value to that type without an error. MySQL
project SQL therefore casts a `replace` whose replacement can be longer than
one character to its bound, the text's characters times the replacement's, as
`CAST(REPLACE(s, a, b) AS CHAR(n) CHARACTER SET utf8mb4) COLLATE
utf8mb4_0900_bin`. The search and the replacement can be columns. As for
`concat`, a bound above 16,383 characters is a `TEXT`, and one above 16,777,216
is refused (PIE-B1002 `text_replace_result_out_of_range`). A single file has no
column lengths, so its MySQL SQL writes the bare `REPLACE(s, a, b)`, which such
a table can cut: use a project for a text that grows.

`Text(n)` of an `Int` is its decimal digits with a leading `-` for a negative
one, at most 20 characters. PostgreSQL project SQL writes
`(CAST(n AS pg_catalog.text) COLLATE "C")`, and MySQL project SQL
`CAST(n AS CHAR(20) CHARACTER SET utf8mb4) COLLATE utf8mb4_0900_bin`, so the
text compares and groups as a `Text` field does.

In a single file, MySQL SQL writes `contains(value, part)` as
`INSTR(value, part) > 0`. `INSTR` compares under its first argument's collation,
which for a literal or a `Text(n)` is not the column's. Such a value beside a
column is therefore written
`INSTR(REPLACE(COALESCE('#', part), '#', value), part) > 0`: `COALESCE` gives
`#` the column's collation, and `REPLACE` keeps it. Like every other comparison
it fails for a literal that the column's character set cannot hold. A literal
that `contains` reads as a column of another relation is still compared under
its own collation.

`matches(value, pattern)` searches for a match anywhere in the text.
It uses the target's native regular expressions. PostgreSQL writes
`value ~ pattern`, MySQL writes `REGEXP_LIKE(value, pattern, 'c')`, and
DuckDB projects use `regexp_matches`. SQLite refuses the call. Use
`^abc$` to require the whole value `abc`, or `abc` to find it inside
a longer string. Case matters by default. A NULL input gives NULL.
The engine interprets the pattern when the statement runs. Syntax,
character classes and invalid-pattern errors can differ by target.

A condition must be a `Bool`: a `where`, `having`, shape `check` or index
`when` condition (PIE-S2202), an operand of `and`, `or` or `not`, and the
condition of a conditional (PIE-S2105). An operand of `and` or `or`, or the
condition of a conditional, of a known type that is not `Bool` is refused also
beside an operand or branch of unknown type that reported no error of its own
and reads no `let` binding with one. A call of one of the functions above but
`coalesce` and `nullif` has the result type its signature gives it (a number
for `abs`) also beside an argument of unknown type, as the call has that type
or fails wherever it runs, and each of its arguments of known type is checked
against the signature. So over a source without a shape `where len(t)`,
`where lower(t)` and `where abs(t)` are PIE-S2202, `not lower(t)`, `t and 5`
(also as the lines `t` and `5` of a `where:` block) and `1 if len(t) else 2`
are PIE-S2105, also through a `let` name bound to such a call, `lower(t) + 1`
is PIE-S2105, `where len(t) + 1` PIE-S2202 and `matches(t, 1)` PIE-S2104, and
`len(t) / 2` is an `Int` division (MySQL `DIV`), while `where t`,
`where coalesce(t, u)`, `where contains(t, "x")` and `year(t) + 1` pass. A call
whose always-null argument, or `Decimal` quotient, leaves its type unknown has
its result type as well: `where lower(coalesce(None, None))` is PIE-S2202 in a
single file and in an EXPLICIT_MODULES relation, with or without JOIN inputs,
and with a `Decimal` field `d`, `sign(d / 2) / 2` is an `Int` division. Over a
source without a shape a `count()` output, and a `count` or `count_distinct`
output whose argument reads a field, is an `Int` to `having`, so with
`c = count()` or
`c = count(t)`, `having c` is PIE-S2202 and `having c and m > 1`
PIE-S2105. These are types that the checks read inside the relation: over
such a row `explain` shows the type of an output of a relation with GROUP BY,
such as `Int` for `c = count(t)` and `len(max(t))`, while every output of a
relation without GROUP BY, also `z = 1`, is of unknown type there, and the
outputs of either are of unknown type to a relation that reads it. An unknown
type that an error of its own explains, or one of a `let` binding it reads,
reports nothing more, and neither does a call whose
argument reads such a binding or a name whose error is reported where it is
bound, such as a forward reference to a later `let` binding.

Selected project SQL admits this closed Q1 surface only when every operand has
an established carrier. A conditional emits `CASE WHEN condition THEN
when_true ELSE when_false END`: NULL conditions take the else branch, and the
two value branches require the same canonical type and physical realization, or
are `Decimal` and `Int` values that SQL converts to
[one type](#decimal-results).
For `--literal-policy bind-safe`, its parameter uses follow that rendered order
(condition, true branch, false branch), not source-tree operand storage order;
the SQL bytes must be consumed with the artifact's `fixed_values` and
`parameter_uses`. A computed relation `order by` uses an established selected
expression from the current result scope, retains its authored direction and
the target's NULL/collation behavior, and rejects hidden-input reuse or an
arbitrary alias fallback.

Single-file `emit-sql` renders `year(x)` as PostgreSQL
`CAST(EXTRACT(YEAR FROM x) AS bigint)` and MySQL `CAST(YEAR(x) AS SIGNED)`,
as project SQL does: MySQL types `YEAR(x)` as its unsigned `YEAR` type, from
1901 to 2155, which a `CREATE TABLE AS` of another year refuses and whose
arithmetic is unsigned. `month`, `day`, `hour` and `minute` render alike on
PostgreSQL and as `MONTH(x)`, `DAY(x)`, `HOUR(x)` and `MINUTE(x)` on MySQL,
which returns them as signed integers. PostgreSQL resolves no `EXTRACT` of an
untyped NULL, so for a `None` argument, also a `let` name bound to `None` or
a `def` argument that is `None`, the PostgreSQL SQL is `CAST(NULL AS bigint)`.

A PostgreSQL or MySQL project source field may spell the microsecond type
`Timestamp` or `Timestamp(6)`. A different precision does not establish the
same physical meaning.

Selected project SQL carries `year`, `month`, `day`, `hour`, and `minute` from
an exactly qualified `Timestamp` source: timezone-free proleptic Gregorian
microseconds over the stated civil interval and PostgreSQL
`timestamp without time zone(6)` or MySQL `DATETIME(6)`. Their results are
physical signed integers with ranges `1000..9999`, `1..12`, `1..31`, `0..23`,
and `0..59`, respectively. `date_of` admits that exact Timestamp carrier and
preserves NULL as a derived Gregorian Date in `1000-01-01..9999-12-31`, emitted
as PostgreSQL `DATE` or MySQL `DATE`; `year`, `month`, and `day` also accept
that derived Date. A `Date` source field requires PostgreSQL `date` or MySQL
`DATE` over the same civil interval without a time zone, as its source's
`row_domain_matches` premise declares, and is carried and compared as the
paragraph on Timestamp and UUID source meaning below describes. Use
`add_months(d, n)` for a whole-month offset. Date has no literal of its own
([a `Text` literal beside a Date](#date-and-timestamp-literals) is read as one),
no parsing, general arithmetic operators or timezone conversion. There is no
arbitrary Python evaluation, user code execution, or general cast language.

## Inline functions (`def`)

A `def` names a reusable scalar expression with typed parameters. Pietto checks
it once where it is declared. Before any call site is checked, it replaces every
call with the def's body and puts each argument in place of its parameter. It
never creates a database function: a call emits exactly the SQL of the same
expression written out by hand.

```pietto
shape Order:
    id: Int
    email: Text | None
    coupon_code: Text | None
    ordered_at: Timestamp

source orders: Order = postgres.table("shop.orders")

def reachable(email: Text | None, coupon: Text | None) -> Bool | None: return email like "%@%" and coupon is None

def in_2026(ts: Timestamp) -> Bool | None:
    return "2026-01-01 00:00:00" <= ts <= "2026-12-31 23:59:59"

table reachable_2026:
    from orders
    where:
        in_2026(ordered_at)
        reachable(email, coupon_code)
    select:
        id
```

`emit-sql --dialect postgres` writes the same WHERE as the hand-written
`("2026-01-01 00:00:00" <= ordered_at <= "2026-12-31 23:59:59") and
(email like "%@%" and coupon_code is None)`:

```sql
WHERE ("ordered_at" BETWEEN '2026-01-01 00:00:00' AND '2026-12-31 23:59:59') AND (("email" LIKE '%@%' ESCAPE '!') AND ("coupon_code" IS NULL))
```

- Where: single files and EXPLICIT_MODULES projects (schema version 2). In a
  project, a module may export a def (`export def pos`) and another may import
  it (`from "models/a.pietto" import def pos`, or `def pos as p`), in either
  list form; a re-export chains as any other. A def that is not exported stays
  a private helper of its module; calling it, or an exported def that is not
  imported, from another module is PIE-S2103 with the export and import to
  write. Naming the def under another kind, as in `export table f`, is
  PIE-S2704 (PIE-S2705 for an `import` item). The def's body and signature
  are checked once, in its module, where an alias in the signature is read as
  the type it expands to there; a call is inlined, and checked, at the call,
  as a call of a local def is, so the SQL is the same as the local def's; a
  `concat` call in its body stays the built-in also in an importer that
  declares a callable `concat`. A def import binding that collides with a
  local declaration (a def or relationship included) or another import
  binding is PIE-S2706 (`; import def pos as <name>`); a module's own def
  collides only with a def or relationship import. A def import binding named
  like a built-in
  function, `Float`, `Text` or `concat` included, is PIE-S2398. A def import
  item that fails, or a def import along an import cycle (PIE-S2703), stops
  the check before semantic analysis, as a def error does. `def *` and a
  `constraint` or `derive` item are PIE-P1000. A LEGACY_FLAT project check
  refuses every def with PIE-S2379. In a package-root project,
  `check --project` and `emit-sql --project` check package modules as
  explicit modules, so a def crosses into another package by these rules
  through a `package:` import target
  ([Modules and relationships](#modules-and-relationships)); `explain
  --project` and the editor check them as `check --project` does.
- Signature: each parameter and the result have exactly one of the types
  `Bool`, `Int`, `Float`, `Decimal`, `Text`, `Date`, `Timestamp` or `UUID`,
  without type arguments, bare when the value is never None and with
  `| None` when it may be None. A type alias declared in the same
  file is read as the type it expands to, as an operator reads one, when its
  chain of aliases ends at one of these types and no alias in the chain has
  type arguments or an `ensure`; its nullability is the one written in
  the signature. Any other alias (such as one imported into a module, or an
  alias of an enum), an enum, `Any`, `Bytes`, `Json`, type arguments or a
  shape (a row type rather than a scalar def parameter) is PIE-S2397. Arguments are
  positional only.
- Body: one `return` expression, on the `def` line or in an indented block. It
  reads only its parameters and may use literals, operators, the built-in
  scalar functions and other defs. Every parameter must be used (PIE-S2397).
  An aggregate or a qualified name is PIE-S2397, and a `window` call cannot be
  written there (PIE-P1000). An `exists`, `scalar` or relation `in` read is
  PIE-S2348 to PIE-S2350. Any other name is PIE-S2102. A parameter may share
  the name of a function: `def f(upper: Text) -> Text:
  return upper(upper)` calls `upper` on its argument. A `constraint` or
  `derive` cannot be called from a body or anywhere else (PIE-S2103).
- Result: the body is typed with the declared parameter types, so a `Text`
  parameter is a `Text` operand that is not a literal: a body that compares
  it with a `Date`, `Timestamp` or `UUID` parameter, such as `return d > s`
  with `d: Date | None` and `s: Text | None`, is PIE-S2105 at the def,
  also when no call passes it a value or every call passes a literal, and a
  `Date`, `Timestamp` or `UUID` parameter takes no `Text` literal argument
  (PIE-S2395), so no def parameter stands for a constant of those types; the
  body can compare with one written as a literal (`return d > "2020-01-01"`).
  Its type must be the declared result type, and a result without `| None`
  needs a body that the checker proves non-null (PIE-S2402). A body is proven
  non-null when every value it reads is non-null, except through `/`, `%`,
  `and`, `or`, `nullif` or `matches`: in a body a comparison, an inclusive chain or
  `+`, `-` or `*` of non-null
  operands is non-null, so `def lt(a: Int, b: Int) -> Bool:
  return a < b` is accepted, and so are bodies such as `not lt(x,
  1)` and `abs(a - b)` over non-null parameters, while MySQL gives NULL for a
  zero divisor of a `Float` or `Decimal` `%` and of a `Decimal` `/`. `is None`, `coalesce` with a non-null argument and
  a conditional with non-null branches are non-null whatever else they read.
  An argument of a def call fits its parameter as it does outside a body,
  every part of it typed as there, where a comparison, an inclusive chain or
  arithmetic keeps its unknown nullability: neither `y + 1` nor `abs(y + 1)`
  fits a parameter without `| None`, also in a body, so `return lt(y + 1, 2)` and
  `return lt(abs(y + 1), 2)` are PIE-S2395 (see Calls below). An argument
  that fits is then read as any other value: with `def idn(x: Int | None)
  -> Int | None: return x`, `return idn(a + b)` over non-null `a` and `b`
  is non-null. A body that is always null
  (the same forms as for arguments below, such as `x + None`) fits only a
  `| None` result, of its type where it has one (`x + None` with an `Int`
  parameter `x` is an `Int`), and a body whose type the checker cannot
  determine, such as `-None if x > 0 else x`, fits none (PIE-S2402), while
  `coalesce(None, None) if x > 0 else x` has the type of `x`, as
  `None if x > 0 else x` does.
- Names: defs share the callable namespace with `constraint` and `derive` (a
  repeated name or parameter is PIE-S2001). A def cannot take the name of a
  built-in scalar, aggregate or window function or of `generate_series`
  (PIE-S2398). Fields, lets and relations are values, not functions, so a def
  may share their names.
- Recursion: a def that calls itself, directly or through other defs, is
  PIE-S2396, wherever in the body the call is written (also in a refused
  position such as a type argument). It is reported at the first def of the
  cycle, and the message names the cycle (`f -> g -> f`).
- Calls: a call passes exactly one argument per parameter (PIE-S2395). Each
  argument's type, after alias expansion, must be the parameter type, with no
  conversion (an `Int` value does not fit a `Decimal` parameter). An
  always-null numeric argument also fits a nullable numeric parameter of
  another numeric type, while retaining its own type, in a project as in a
  single file (`fn(None + amount)` for `def fn(x: Float | None)`), and project
  SQL writes the inlined argument as above; it does not fit a Text or
  non-null parameter. An argument
  that is nullable, or whose nullability is unknown, does not fit a parameter
  without `| None`; `id + 1` is such an argument even when `id` is never None.
  An argument that is always null (`None`; a sign, `not`, arithmetic or
  comparison with an always-null operand, such as `id + None`; or a
  `coalesce` or conditional of such values) fits only a nullable
  parameter, and its type is still checked when it has one: `id + None` is
  an `Int` and a comparison such as `id == (id + None)` is `Bool`. A def
  argument is checked as it is
  written into SQL, with each `let` name replaced by its value: the type,
  nullability and errors of the value written there by hand decide whether
  it fits. With `k = None`, `j = coalesce(k, n)` and `m = id + None`, the
  arguments `k`, `k + 1` and `m` are null, and `lower(k)` and `j` are
  `Text | None` and `Int | None`, as `lower(None)` and
  `coalesce(None, n)` are. Over a source without a shape a `let` value has
  the type it has written there: with `u = True` or `u = a is None`, the
  argument `u` is a `Bool` that is never None, while `u = coalesce(a, 1)`
  stays unknown, as the field `a` is. A `let` name whose binding has an error of its own is
  not replaced, so that its error stands alone; nor is one that is an
  unknown field where it is read, as in a grouped select item (PIE-S2102);
  and one that an aggregate argument reads is checked with its binding's
  type, and is null where its value written in is null. These are
  PIE-S2395 at the call, also when the call is in a def
  body, reported once however many times the body uses the argument and
  only for the innermost call that does not fit: an argument that does not
  fit is unknown to every expression around it, also through a built-in call
  such as `len`, and to an aggregate whose argument it is or is part of, also
  as the value of a `let` name the aggregate reads, which adds no
  PIE-S2315 beside it when it accepts the argument's form for some argument
  type, as for a field of unknown type: `count(nn(n + 1))` is PIE-S2395
  alone, also through a `let` name the aggregate reads, with `w = n + 1` or
  `j = n` and `w = j + 1`, and so are `count(nn(n + 1) + 1)` and `count(w)`
  with `w = nn(n + 1)`. A form the aggregate accepts for no argument type
  is PIE-S2315 too: `count(nn(upper(text)))` is PIE-S2395 and PIE-S2315, as
  `count(upper(text))` is PIE-S2315, also through a `let` name the
  aggregate reads, with `w = upper(text)` or a constant such as `w = 1.5`,
  and `min(nn(n) + 1)` is both, as `min(n + 1)` is PIE-S2315.
  A null argument is no exception: `sum(nn(None))` is PIE-S2395 and
  PIE-S2315, as `nn(None)` outside an aggregate is PIE-S2395, and so is
  `sum(nn(k))` with `k = None`, while `count(nn(n + None))` is PIE-S2395
  alone, also as `count(nn(w))` with `w = n + None`. A
  select output that is a field or `let` name passed to a def it does not
  fit, a group key included, has no type, as a computed output with an
  error has; in a project its relation then fails with that error, and a
  relation that reads it follows that error and reports nothing of its own.
  An argument with an
  error of its own that leaves its type unknown, such as a comparison with
  the null literal (`text == None`, PIE-S2105) or `k + zz` with an unknown
  field `zz`, is not checked against its parameter. A `let` value is typed
  as it is written wherever it is read (see Relations), so a value that is
  ill-typed once the null it reads takes its type reports its errors in its
  binding, at their own positions, whether a def argument, another
  expression or nothing reads it, and an argument that reads it is checked
  against its parameter when the value still has a type: with
  `i = upper(k) + 1`, the binding `i` is PIE-S2105, as `upper(None) + 1`
  is, and with `d = len(j) + len(j)`, the binding `d` is two PIE-S2104, one
  at each `len`, as the value written by hand is. The argument `lower(j)` is
  PIE-S2104 at `lower`; `lower(j) == "a"` passed to a `Bool`
  parameter is that PIE-S2104 and PIE-S2395, as the comparison is still
  `Bool` of unknown nullability; and with `w = lower(j) is None`, the
  binding `w` is PIE-S2104 and, in a single file, `w` passed to an
  `Int` parameter is PIE-S2395, as `w` is a `Bool` that is never None (a project
  check does not check an argument that reads a binding with an error of its
  own). An argument whose type is unknown for another reason is not checked
  either, as the same expression written
  by hand is not: a field of a source without a shape; `None` inside `and` or
  `or`, such as `None and True`; or an always-null value other than `None`
  that has no type, such as `-None` or `None + None` (while `id + None` is
  an `Int`), inside `coalesce`, `nullif`, a conditional or an `in` list, as
  in `coalesce(-None, n)`, except a conditional, `coalesce` or `nullif` whose
  every value is `None`, which takes the type beside it there as `None` does
  (see Expressions): `coalesce(None if b else None, n)` is checked as
  `coalesce(None, n)` is. A built-in call whose signature fixes its result type
  has that type whatever the types of its arguments are, unless an
  argument's own error, or a `let` binding's, explains them (see
  Expressions), so its type is
  checked: over a source without a shape `len(t)` passed to a
  `Text | None` parameter is PIE-S2395. Its nullability then follows from
  an argument of unknown type and is not checked, as that argument's is not:
  `lower(t)` and `year(None)` pass a parameter without `| None` as `t` does,
  also through an operator, a conditional or a `let` name, as in `len(t) + 1` or
  `k` with `k = lower(t)`. A comparison with null is never true
  wherever the expansion puts it:
  `low(None)` with `def low(x: Int | None) -> Bool | None: return x < 3`
  is PIE-S2105 at the call, as `None < 3` is by hand, unless the null
  argument (also a `let` name bound to `None`) does not fit its parameter,
  which is then the one error. An argument cannot use the legacy whole-relation
  reads (`exists`, `scalar` or relation `in`) yet (PIE-S2395). A checked ANY
  expression is instead an ordinary Bool scalar argument; each repeated or
  discarded occurrence retains its own scope and validation obligations.
- Positions: a call is refused (PIE-S2397), in a def body as anywhere else,
  where the written form must be a literal, a field or a window call that
  Pietto checks by a rule of its own. This includes the window function
  itself, its arguments and the frame. A call can compute a row key in
  PARTITION BY or ORDER BY, including in a named window. Other refusals
  include a call as a table function or in its input, LIMIT, a VALUES row,
  a source connector, a type argument and the ORDER BY of a grouped relation.
  The message names the innermost such position. A window
  call may itself be an argument, as in a
  QUALIFY `top(row_number() window(order by id))`. Anywhere else the argument's type
  and nullability are checked wherever the expansion is typed. These
  positions are not typed today, so the type and nullability of an argument
  there are checked no more than the same expression written by hand (the
  argument count, relation-read and position rules above still apply): a type
  or field `ensure`;
  in a project check, the ungrouped `order by` of a relation without JOIN inputs
  that is not `select distinct` (`emit-sql --project` blocks a mismatched
  argument there with PIE-B1003 without naming it; with JOIN inputs or
  `select distinct` the argument is checked).
  In a project, a mismatch is reported where the same error written by hand
  would be: where a project reports the errors of a position as PIE-S2333 at
  the relation, such as a grouped `having` or an aggregate argument
  without JOIN inputs (whose own aggregate and grouping errors it reports as
  a single file does), a select over a VALUES let, the ORDER BY of a
  global-aggregate query or the WHERE of a `select distinct` relation or one
  with QUALIFY that has a `let` binding of unknown type, such as `k = None`,
  the mismatch is PIE-S2333 there too, also for a `let` name that an
  aggregate reads, which is checked with its binding's type.
- Expansion: each call becomes one parenthesized expression. An argument that
  the body uses n times is written n times in the SQL, as it would be by hand:
  with `def twice(x: Int | None) -> Int | None: return x + x`, the item
  `d = twice(id + 1)` for `id: Int` in a single PostgreSQL file emits
  `(CAST("id" AS bigint) + 1) + (CAST("id" AS bigint) + 1) AS "d"`. No inlined
  function is volatile: a `def` body cannot read `now()` (PIE-S2387), a
  `random` or UUID generator is an unknown function (PIE-S2103), and an
  aggregate argument gives one value per group, so the results do not
  change. Every inlined node keeps a real location:
  the body is at the call, and each use of an argument is at the argument's
  own text. An error inside an argument (other than a PIE-S2395 mismatch,
  which is at the call) is therefore reported at the argument, and an error
  that the body makes with its arguments at the call. A call is written once,
  so each such error is reported once, however many times the body uses the
  argument and however many body nodes make it: `low(None)` with
  `def low(x: Int | None) -> Bool | None: return x < 3 or x < 4` is one
  PIE-S2105 at the call, also when the call is itself an argument. This holds
  in a single-file check and in a project check, a JOIN ON condition and a
  query header parameter that cannot give a count (PIE-S2358)
  included. A def body is checked at the def before any call, and there a
  single-file check reports an error in a call as often as its expansion
  makes it, except an argument mismatch (PIE-S2395), which is reported once
  as at any call (with `def dup(x: Int) -> Int: return coalesce(x, x)`, a
  body `dup(True)` is one PIE-S2395), and an error in an operand that a
  comparison chain copies, including an error anywhere in that operand's
  text, which is reported once; for example, `x` in `0 < x < 10` is copied.
  The value of an inclusive chain `lower <= value <= upper` is not itself
  copied, so its error is reported as often as the expansion makes it unless
  the error lies in copied operand text, either around that chain or nested in
  its value.
  An explicit-module project check reports a diagnostic equal to an earlier
  one once, at its first position, so it reports each such error once. With
  its arguments, one expansion has at most 1000 expression nodes and 64
  levels of nesting (PIE-S2399); every expression counts, also those in a
  window call's arguments and specification and in a cast's type arguments.
  <a id="expansion-limit"></a>The expansions of one file or project add at
  most 1,000,000 expression nodes to it together: the body of each `def` call,
  what `max(a, b)` and `min(a, b)` write out, each argument once for every
  use after the first, and each output that the condition of a `check` block
  reads, once for each read. The call that passes the limit is PIE-S2399, once
  in a module, and no later call of that module is expanded. A condition that
  passes it is PIE-S2399 at its `ensure`, once for each such `check` block, and
  the other blocks are still checked. Where the calls of a module and such
  conditions pass the limit only together, each `check` block of the module is
  PIE-S2808 at its `ensure`, and the message quotes PIE-S2399. Such an input would
  take more than 1 GB to check. Compute a value that many outputs repeat once, in a
  `let`, and the outputs that a condition repeats in an earlier table.
  A single file counts the 450 levels of an expression (PIE-S2006, see
  Expressions) with every call in it replaced by its expansion, so a call
  nested 400 levels deep whose body nests 60 levels makes the expression 459
  levels deep.
- Reporting: an error in a def itself (PIE-S2001 for a def, PIE-S2396 to
  PIE-S2399, PIE-S2402, or any error in its body, such as a PIE-S2395
  mismatch or a PIE-S2105 of a call written there), a wrong argument count or
  a relation-read argument stops the check of the file before semantic
  analysis, so other semantic errors appear once these are fixed. In a
  project these are reported with the file's parse and pre-admission
  diagnostics, take the place of its capture and header checks, and no
  project semantic analysis runs. Type and nullability mismatches of
  arguments (PIE-S2395) at a call outside a def body are reported during
  semantic analysis with the other errors. A problem that only the position
  of a call can cause, such as a form that `having` does not support, is
  reported at the call.
- `explain` does not list defs. Their effect is part of the expressions they
  were inlined into, and lineage locates each use of an argument at the
  argument.

## Aggregates and grouping

Since `0.1.11`, Pietto admits an explicitly named SELECT expression
that wraps direct aggregates in scalar calls or arithmetic (`+`, `-`, `*`,
`/`, `%` and unary signs). Outside aggregate arguments it reads only GROUP BY
keys and literals. Each aggregate keeps its argument and JOIN fan-out rules;
each scalar keeps its type rules. A computed `let` key is the same binding
listed by GROUP BY, not another binding with an equal expression.
For `qty: Int | None`, examples are `total = coalesce(sum(qty), 0)` and
`ratio = sum(qty) * 100 / count()`. In a single file,
`rounded = round(avg(amount), 2)` works for `amount: Decimal | None`;
`avg(Int)` and `avg(Float)` return Float, whose two-argument `round` remains
refused. Project Decimal `avg` remains refused.

In a grouped query with a real SELECT aggregate, another named output may
use only group keys and literals, such as `label = id + 1` or `fixed = 7`.
The whole grouped query still needs an aggregate. Without GROUP BY, a separate
`fixed = 7` beside `n = count()` remains PIE-S2312; `n = count() + 1` is
accepted. Single-file ORDER BY of a standalone literal output stays
PIE-S2380; a project can order by its already projected value port.
HAVING and ORDER BY keep their selected-output namespaces and existing syntax.

This first version adds no casts, constructors, conditionals, comparisons,
windows or generators around aggregates, no nested aggregates, no non-key
raw fields outside aggregates, and no references to another output of the
same SELECT. A window beside such an output reads the group's keys and direct
aggregates, never the composed output (PIE-S2102 at its name).
Over an unknown input row a composition whose count result can be typed may
pass `check`, but emission retains its refusal. The existing two-query route
remains accepted; the [worked example](../examples/queries/aggregate_composition.pietto)
places both forms beside typed inputs. PostgreSQL projects admit only
qualified carriers. A MySQL project emits such an output, for example
`max(qty) - min(qty)` or `coalesce(max(qty), 0)`, when it admits each of the
output's aggregates and scalars alone. Where the result of one of them depends
on the target, as that of `lower` does, the page says so at the function, and
the output depends on the target in the same way, in one query as in two.

The current aggregate family is:

```text
count count_distinct sum avg min max stddev variance pvariance pstdev median quantile string_agg first last
```

Each gives its finished value only: there is no public aggregate state that
a later aggregate merges, and an aggregate inside another is PIE-S2311
(`Nested aggregate count() is not supported`). To aggregate again, select
the value under a name and aggregate it in a query that reads it with
`from`.

`string_agg(value, delimiter, order by key[, key ...])` accepts two Text row
expressions and at least one internal order key. It preserves every key,
direction, duplicate and tie exactly as written; it adds no tie-breaker and is
not a window aggregate. PostgreSQL emits it; MySQL refuses it rather than use
a truncating session-dependent aggregate. Over a source without a shape it is
still an aggregate projection: beside another projection, a window included,
without GROUP BY it is PIE-S2312, as `max` is, and `emit-sql` refuses it with
PIE-B1000 there, as it refuses every aggregate over such a source (see below).
Over JOIN rows a project refuses a value that reads no field of the JOIN's
inputs, as in `string_agg("x", ",", order by orders.id)`, with PIE-S2315, as
it refuses the one of `count(lower(None))` there.

An aggregate reads a `let` name inside its argument as the name's value,
as it reads a `let` name that is its whole argument (PL.48 (1)). After
`let d = qty * 2`, a single file and an EXPLICIT_MODULES project accept
`sum(d + 1)`, as they accept `sum(qty * 2 + 1)`, and the single file's SQL
on PostgreSQL and on MySQL is that of `sum(qty * 2 + 1)`. After
`let d = qty` on a single known input, `min(d + 1)` also passes. Both modes
report PIE-S2315 for `first(d + 1, order by id)` and for `sum(d + 1)`
after `let d = qty % 2`.
A project reads the `let` column of its row stage, also over JOIN rows,
and a `schema_version = 1` project reads the name as its value in a
relation without GROUP BY.
A `let` name passed to a `def` inside the argument must fit its parameter
as the value written in place must. Over a source without a shape the name
is read as its value too: after `let d = x`, `sum(d + 1)` is accepted,
while `min(d)`, `max(d)`, `median(d)`, `quantile(d, 0.5)` and `stddev(d)`
keep PIE-S2102 (see below).

`count()` lowers to `COUNT(*)`; supported `count(field)` forms count non-null
field values. MySQL may count the rows of an `Int` operation that cannot be
NULL, such as `count(n * 100)` of a non-null `n`, without computing it: an
overflow there fails the statement on PostgreSQL and not on MySQL. `count` of a `Bool` field counts its False values too; to count
the True ones write `sum(1 for o in group if o.paid)` (PIE-S2388 warns). The selected project numeric boundary admits Int unary `+`/`-`,
`abs` and binary `+`, `-`, `*` only when the compiler can propagate a signed
range that intersects the signed 64-bit range on PostgreSQL and MySQL. The
result keeps its operands' own
integer type where the range fits it; on PostgreSQL an operation on `int2` or
`int4` operands whose range leaves that type is computed in `bigint`, its first
operand written `CAST(x AS pg_catalog.int8)`, and MySQL computes every Int
operation in signed 64 bits. On PostgreSQL an operation on `bigint` operands
whose range may leave signed 64 bits, such as `qty + 1` over a `bigint` field,
is emitted unchanged: PostgreSQL's `bigint` operators are checked, so a value
outside signed 64 bits is never returned wrapped; the statement may fail at
run time with SQLSTATE 22003 (`bigint out of range`) instead, and whether and
when it fails depends on the execution plan. The result's range is the part
of the exact range inside signed 64 bits. PostgreSQL may also raise the error
while it plans the statement, wherever it reduces such an operation's
operands to constants, as in `(9223372036854775807 if True else 0) + 1` or
`coalesce(9223372036854775807, id) + 1`, or through a bound slot or parameter
value: the statement then fails even over no rows, or with the operation in a
branch no row takes. A range wholly outside signed 64 bits, as that of a
constant such as `9223372036854775807 + 1`, stays PIE-B1002, as such an
operation could only fail.

In MySQL projects, a signed `SMALLINT`, `INT` or `BIGINT` field and a
computed signed value with proven bounds can take part in checked integer
arithmetic. The same rule applies to nullable and non-null inputs, including
`abs(n)`, `n + 1`, `-(a + b)`, an ORDER BY or window key, and an aggregate
argument such as `min(qty + 1)`. MySQL raises error 1690 (SQLSTATE 22003)
if the operation overflows when evaluated. It also raises that error for a
product of exactly -2⁶³, which PostgreSQL returns, unless a factor is 1 or -1.
The `my_signed_int` result
retains the part of its computed range inside signed 64 bits. Query
parameters still require their binding checks. `abs` on an `Int` has the
same overflow boundary as unary minus. `abs` of a `Float` or `Decimal` keeps its argument's carrier. It also admits `avg(Int)` for a direct
Int input with `int_range` evidence, casting that input to the target Float
carrier before aggregation. Empty and all-NULL inputs remain NULL. A project
`min` or `max` keeps its argument's carrier, except that on MySQL a grouped
one of a `SMALLINT` or `INT` is emitted as `CAST(MIN(x) AS SIGNED)` and is a
`my_signed_int` with the argument's range, whatever its aggregation reads: a
base table, a view or a stage (a WHERE, a `let`, another query or a JOIN).
MySQL keeps such an extreme of a base-table column the column's type but
returns one of a view's column, or over a stage it merges, as `BIGINT`, and
keeps the column's type over a stage it materializes, such as a query that
ends in `limit`; Pietto cannot tell a view from a table, and the cast makes
each `BIGINT`. A set operation therefore reads it as a 64-bit `Int`, as the
set operation rules above state. A `min` or `max` over a window, or of
such an already cast extreme read from another query, keeps its argument's
carrier and no second cast.

MySQL types `-x` as `DECIMAL` where it knows `x` as a constant below zero when
it resolves the statement, also through a view or a query that it merges, and a
`DECIMAL` passes the end of signed 64 bits without an error. MySQL project SQL
therefore writes the negation of an `Int`, except of a literal, as
`(CAST(0 AS SIGNED) - x)`, which is `BIGINT`. Single-file SQL writes
`CAST(0 AS SIGNED) - x` where `x` is built from literals, constants and null tests
alone, as in `-(-2)`, or in `-low` after `low = -2` in another table. It keeps
`-x` for a literal of 0 or more and elsewhere, also over a source column, because
`0 - x` of an `UNSIGNED` column fails with error 1690
and a single file does not say which columns are; there the negation of a MySQL
view's own constant below zero is still a `DECIMAL`.

PostgreSQL single-file and project SQL emission emit `sum(Int)` as
`CAST(SUM(CAST(x AS pg_catalog.int8)) AS pg_catalog.int8)`: the
sum accumulates exactly and its result is a nullable `Int` over the whole
signed 64-bit range, and a sum outside that range is the run-time error
SQLSTATE 22003, never a wrong value, by the same rule. Project MySQL SQL uses a guarded sum because
`CAST(DECIMAL AS SIGNED)` alone clamps out-of-range totals. An admitted
signed integer row expression such as `sum(qty * 2)` checks each operation
and guards the exact sum before converting it to `SIGNED`. An operand can be
an `Int` header parameter (`sum(qty * factor)`). The three uses
of the argument in the guard are identical, so a parameter there has three
`?`. A direct field sum still
requires one of the forms below. Otherwise emission reports PIE-B1004
(`sum_range_proof_missing`). A single file emits `SUM`.

The original S02 form is a direct `sum` of a nullable
`BIGINT` field of a source declared in the query's own module, read by its
own name (`a` or `rows.a`), as the whole value of a SELECT item of the
emitted `query` or `table` (parentheses and any `def` whose inlined body is
the field, as in `sum((a))` or `sum(idf(a))`, count as it), which reads
its source through one WHERE at most, groups by at most one non-null `Int`
field of that source or not at all, selects only that key (under any name,
or not at all) and direct aggregates, of which its aggregation holds `sum`,
`count` and `min` only, and as written holds no `let` (a relation alias
or a window, read or not, included),
window, JOIN, HAVING, DISTINCT, ORDER BY, LIMIT, bind-safe `?` or read of
another relation (an imported source, aliased or not, included). There it
emits `CASE WHEN SUM(x) > 9223372036854775807 THEN
CAST(9223372036854775807 AS SIGNED) + CAST(1 AS SIGNED) WHEN SUM(x) <
-9223372036854775808 THEN CAST(-9223372036854775808 AS SIGNED) - CAST(1 AS
SIGNED) ELSE CAST(SUM(x) AS SIGNED) END`: the exact `DECIMAL` sum is
narrowed in range, and outside it the `BIGINT` arithmetic of its branch
raises error 1690 (SQLSTATE 22003), never a clamped value; the result is a
nullable `Int`, NULL for no or only NULL values.

Since `0.2.2` (MC G1), the S02 cell also takes a `sum` of a non-null
`BIGINT` field or of a nullable or non-null `INT` field, and a `sum` whose
argument is the name of a value `let` of the query whose value, as written,
is a read of one `BIGINT` or `INT` field, nullable or not (`let t = n`,
`sum(t)`; parentheses and an identity `def`, in the `let` or around the
name, count as above). Every `let` of the query must then be such a
binding, read at least once, and every read of its name must be the whole
argument of a `sum`; more than one is allowed. A `let` chain (`let u = t`),
a `let` whose value is anything else, a `let` read in a WHERE, as the GROUP
BY key, in a `count`, a `min` or anywhere else, a value `let` that nothing
reads, a relation alias or window, a `sum` of a `SMALLINT` field, S02's own
`SMALLINT` reads beside a G1 `sum` (a non-null `SMALLINT` GROUP BY key, or a
`count` or `min` of a `SMALLINT` field, which no G1 form reads, so that only
the cell above takes them, beside sums of nullable `BIGINT` fields alone)
and everything else the paragraph above excludes keep the blockers they
have without G1. For example, `let t = a + b` followed by `sum(t)` reads a
computed column and still gives PIE-B1004
`sum_range_proof_missing`. Writing `sum(a + b)` directly
uses the checked row expression above. The `sum` in G1 is the cell's
guarded `SUM` over the field, read through the `let`'s stage where there is
one, as the PostgreSQL SQL of the same query reads it, and its result is
the same nullable `Int` whatever the field's width.

Since `0.2.2` (MC G2), the S02 cell's aggregation may also hold any number
of sums, the same argument more than once included, and beside them a
`count_distinct` of one direct read of a `BIGINT`, `INT` or `VARCHAR` field
and a `max` or `avg` of one direct read of a `BIGINT` or `INT` field, each
the whole value of a SELECT item (parentheses and an identity `def` count as
above); `count` and `min` stay as above, never of a `let` name. It may group
by any number of fields of `BIGINT`, `INT` or `VARCHAR` storage, nullable or
not, each selected under any names, more than once, or not at all. S02's own
key stays as above: one non-null `Int` field of any storage, beside sums,
counts and mins only, and S02's own `SMALLINT` reads, that key of `SMALLINT`
storage or a `count` or `min` of a `SMALLINT` field, only in the S02 cell
as the paragraph before the G1 one states it, which no G2 form widens: no
`let`, every `sum` of a nullable `BIGINT` field, one key at most. Another
aggregate beside a sum (`stddev`, `variance`, `pvariance`, `pstdev`,
`median`, `quantile`, `string_agg`, a conditional count, `any`, `all`, a
`count_distinct` of two fields; a conditional `sum` only as G7 below opens
it), a `max`, `avg` or
`count_distinct` of an expression, a `let` name or a field of another
storage, a GROUP BY key of another storage (a `Bool` included) and
everything the paragraphs above exclude keep the blockers they have
without G2, object for object: `avg(k * 2)` beside a sum keeps the sum's
PIE-B1004 `sum_range_proof_missing`. Each `sum` is the cell's
guarded `SUM`; the keys, the other aggregates, FROM, WHERE and GROUP BY are
the MySQL SQL of the same query with each `sum` written `max`. A `min` or
`max` of an `INT` field among them is the cast `my_signed_int` that the
paragraph above on `min` and `max` states, whether it reads the source
directly or through a stage.

Since `0.2.2` (MC G3), a query in that cell with at least one GROUP BY key
may also hold HAVING, ORDER BY, LIMIT and DISTINCT. Each HAVING line is
output OP literal, written in that order (`x > 10`): one selected output,
named alone, compared with an unsigned `Int` literal (`==`, `!=`, `<`,
`<=`, `>`, `>=`; a `def` call counts as the literal it returns), the lines
joined by `and`; the output is a `BIGINT` or `INT` key or an aggregate
other than `avg`, and a line that reads a `sum` is its block's only line.
Each ORDER BY key is a selected output named alone, ascending or `desc`: a
`BIGINT`, `INT` or `VARCHAR` key or an aggregate other than `avg`. A
`limit n` of 1 or more follows an ORDER BY whose first key is an aggregate,
and `select distinct:` stands beside no `avg`. A HAVING line written
literal first (`10 < x`), one that reads a `sum` beside another line,
compares two outputs, uses `or`, reads a `Text` key, an `avg` or S02's own
`SMALLINT` key, a LIMIT with no ORDER BY, after keys only or after a key
first, `limit 0`, an ORDER BY key that is an `avg` or S02's own `SMALLINT`
key, DISTINCT beside an `avg`, any of these clauses with no GROUP BY key,
and any of them in a query that groups by S02's own `SMALLINT` key or
holds a `count` or `min` of a `SMALLINT` field (which no G3 form reads)
keep the blockers they have without G3, object for object. Each `sum` is
the cell's guarded `SUM` inside the aggregation stage, and HAVING, ORDER
BY, LIMIT and DISTINCT read its column there, as the PostgreSQL SQL of the
same query reads its checked sum: the clauses, the keys, the other
aggregates, FROM, WHERE and GROUP BY are the MySQL SQL of the same query
with each `sum` written `max`. The G3 two-database qualification
observed what follows on both databases and every route: a HAVING line
that reads a `sum` reads it in every group, so an out-of-range sum fails
the statement even where the line would drop that group, and every group
that HAVING keeps is computed whether or not the LIMIT returns it.

Since `0.2.2` (MC G4), a statement in that cell may also name and reach
its rows in other ways. Each `query` or `table` may declare relation
aliases (`let r = rows`) of the relation that its FROM reads, read by
`from r` or not at all, and windows that nothing reads; each field read
may be qualified by the name under which the query reads its relation
(`rows.a`, `r.a`, `base.a`); and the source may be declared in another
module and imported, under its own name or another, directly or through
re-exports. The query may read, in place of the source, one upstream
`query` or `table` of its module (declared there or imported) that reads
the source so through one WHERE at most and nothing else: a plain
upstream whose SELECT items are field reads under any names, or an
aggregating one that is itself a query of the cell with at least one
GROUP BY key and at least one `sum`. The query reads an upstream column as
a field of the column's carrier: a field or key keeps its field's, a `sum`
is a nullable `Int`, a count a non-null `BIGINT`, a `min` or `max` keeps
its field's, but one of a `SMALLINT` or `INT` field is the `my_signed_int`
of its MySQL `CAST(... AS SIGNED)`, and an `avg` is a `DOUBLE`. A `sum`
of the query may read a `sum`, count, `min`, `max`, key or field column,
while its keys and the arguments of its `max`, `avg` and `count_distinct`
keep the storages above, so an upstream `min` or `max` of a `SMALLINT`
or `INT` field is neither, and its `min` reads an upstream `min` or `max`
only of a `BIGINT` field. A `count` or `count_distinct` of an upstream
`min` or `max`, and a `min` or `count` of an upstream `avg`, keep their
MySQL blockers. Over an aggregating upstream the
query holds a `sum`, reads every `sum` of the upstream as the argument of
one of its aggregates, directly or through a `let`, and has no WHERE,
HAVING, ORDER BY, LIMIT or DISTINCT; over a plain upstream the clauses
stay as above. An alias of an alias, an unread alias of a relation that
FROM does not read (a second import name of FROM's upstream included), a
window that is read, a third level (but for G8's chains and the s03n
paragraph's third levels below), an upstream declared as a relation
`let` block of the query, an upstream with a JOIN, a clause, a header
parameter or a bind-safe `?` (but for G5's below), a plain upstream with
a `let` or an item that computes, an aggregating upstream with no key, no
`sum` or a `sum` that the query does not read (a mention in an unread
window is no read), any of these ways beside S02's own `SMALLINT` reads (a
`SMALLINT` GROUP BY key, or a `count` or `min` of a `SMALLINT` field, at
either level), which keep S02's own cell as the G1 paragraph states, and
everything the paragraphs above exclude keep the blockers they have
without G4, object for object. Each `sum`, at either
level, is the cell's guarded `SUM`; everything else is the MySQL SQL of
the same statement with each relation alias and unread window dropped,
each read unqualified, each import declared in place and each `sum`
written `max` at both levels. The G4 two-database qualification observed
what follows on both databases and every route: each `sum` of an
aggregating upstream is a column of its aggregation stage that the query
reads under no filter, so an out-of-range one fails the whole statement.

A query of these forms, and of every form below, may declare header
parameters. No parameter changes the type or the range of what a `sum`
adds up, so each stands wherever the form takes any literal of its type: in
the WHERE, under every operator
and call that takes the literal there; as the right side of a HAVING line,
under all six comparisons; as the LIMIT; as the `L` of a conditional sum's
`o.f > L`; and, with a JOIN, as the number of an `on` comparison. A
parameter that nothing reads puts nothing in the SQL. A part that a form
below admits with one written number alone, such as `paid >= 0` in the MC
s03n paragraph, takes no other literal and no parameter.

Since `0.2.2` (MC G5), a statement in that cell may also hold bind-safe
placeholders. Under `bind-safe` a WHERE literal of the query or of a plain
upstream is a placeholder bound with its value (a negative literal a
minus over its magnitude's) where the MySQL SQL binds one; a literal it
keeps inline, such as the direct `Int` minimum `-9223372036854775808`,
a `coalesce` default, a `contains` needle, a HAVING literal or a LIMIT,
stays inline
(`where coalesce(a, 0) > 3` binds the 3 alone). A bind-safe
literal in an aggregating upstream's WHERE, one in a statement
with a conditional `sum` (whose test's literals the G7 paragraph below
keeps inline under `bind-safe`), one beside S02's own `SMALLINT` reads (a
`SMALLINT` GROUP BY key,
or a `count` or `min` of a `SMALLINT` field), which keep S02's own cell as
the G1 paragraph states, and everything the paragraphs above exclude keep
the blockers they have without G5, object for object. Each `sum` is the
cell's guarded `SUM`; everything else, every placeholder, its cast, owner,
physical type and server index and every fixed value included, is the
MySQL SQL of the same statement under the same header and policy with
each `sum` written `max`. A compiled template re-derives the statement for
each binding
and replays the same bytes. The G5 two-database qualification observed
what follows on both databases: G3's evaluation rules above hold with
each bound value in place of the literal it stands for, under prepared
execution as under the text protocol. A parameter bound to None has one more
case. A HAVING line or arithmetic that reads it beside a `sum` gives NULL
whatever the total is, and a database may leave such a total out: where it is
outside the 64-bit range, a custom plan of PostgreSQL answers without it (a
HAVING line then keeps no group), and a generic plan of PostgreSQL and MySQL
fail with the range error.

Since `0.2.2` (MC G8), MySQL project SQL also emits each `sum` of an `Int` of a
statement whose definitions form a chain of levels: the selected `query` or
`table` reads by `from` one definition declared in its module, by its own name,
which reads one in turn, down to a source of the module, three levels or more,
or down to the per-order level below, two levels or more. Each level is a plain
level, whose SELECT items read the level below's columns by their own names,
under any names, with one WHERE at most; an aggregate level in the S02 cell as
G1 and G2 widen it, which below the top groups by one key at least and holds a
`sum`; or, as the bottom only, the per-order level of the
[style page](style.md)'s two-level example, names and item order aside: over a
source of shape `Order` (a non-null `BIGINT` `id`, a non-null `INT`
`customer_id` and a non-null `BIGINT` `amount`, each over its storage's whole
range, exactly these fields in this order, and its one key `unique(id)`) and
one of shape `Item` (`id` and `order_id`, two non-null `BIGINT`s, and no key),
`let i = items`,
`left join i on i.order_id == orders.id`, grouped by
`orders.id, orders.customer_id, orders.amount` and selecting those three and
`count(i.id)`. The level above it is T1's second level: grouped by the customer
and selecting the customer, `sum(amount)` or `sum(lines)`, each at most once
and at least one sum, with
no WHERE. A `sum` reads a field of `BIGINT` or `INT` storage carried up from
the source, or a sum or a count of the level below, directly or through a value
`let` of its own level as G1 reads one; a key reads a field of `BIGINT`, `INT`
or `VARCHAR` storage; `count` and `count_distinct` read a field as G2 admits,
but no `count` or `min` reads a `SMALLINT` field, which only S02's own cell
takes, as the G1 paragraph states; `min`, `max` and `avg` read a field as G2
admits, and also a `min` or `max` column of a `BIGINT` field, but no other
`min` or `max` column: one of a `SMALLINT` or `INT` field is, as in the MC G4
paragraph above, the
`my_signed_int` of its MySQL `CAST(... AS SIGNED)` at every level above it, and
no aggregate, a `min` included, reads it or one of a `Float`, `Decimal`, `Date`
or `Timestamp` field. Every sum of a level below the top is read by a `sum` of
the next aggregate level, or reaches the result through plain levels, and no
level above the lowest one with a `sum` has a WHERE, so every sum of every
level is computed and an overflow at any level fails the whole statement. Two
levels over a source (but for the MC G4 upstream above, as that paragraph
states it), a level that reads anything else, a conditional sum at any level
(MC G7 below opens it in one level only), a JOIN above the bottom, a sum, count
or `avg` as a key or under another aggregate than `sum`, a `min` or `max` as a
key or summed, one of a field that is not `BIGINT` under `min`, `max` or `avg`,
a lower aggregate level without a key or a `sum`, a per-order level over other
sources, keys, carriers or JOIN (S03's and MC G6's below among them, but for
what the MC s03n paragraph below opens), a relation alias, an unread window, an
imported definition, a read qualified by a definition's name, HAVING, ORDER BY,
LIMIT, DISTINCT, a bind-safe `?` (which MC G3 to G5 above
open over one or two levels only) and everything the paragraphs above exclude
keep the blockers they have without G8, object for object: PIE-B1004
`sum_range_proof_missing` at the sums of the lowest definition
that holds one, where that is their blocker. Each `sum` is the cell's guarded
`SUM`, a nullable `Int`; every level's keys, other aggregates, plain items,
`let` stages, FROM, the per-order JOIN, WHERE and GROUP BY are the MySQL SQL of
the same statement with each `sum` written `max`.

Since `0.1.12` (Phase77 S03), MySQL project SQL also emits each `sum` of an
`Int` of a statement that is, names aside, one of nine forms its
qualification ran on both databases, the selected definition's SELECT items
a subset of its form's with one sum at least and T1's or T2's `per_order`
exactly its form's, each in any order and under any names: over
a source `orders` (non-null `BIGINT` `id` with a declared unique key, `INT`
`customer`, nullable `BIGINT` `amount`, non-null `BIGINT` `nn`, nullable
`Bool` `flag`) and a source `items` (non-null `BIGINT` `id` and `order_id`,
nullable `BIGINT` `qty`), exactly these fields in this order for J1 to T2,
whose JOIN carries every field of both, C1 `from orders group by customer` selecting
`customer` and `sum(o.amount for o in group if o.flag)`, C4 the same over
`o.nn`, C2 `from orders` selecting `sum(o.amount for o in group if not
o.flag)` and `sum(o.amount for o in group if o.flag is None)`, C3 `from
orders` selecting `sum(o.amount for o in group if o.id > L)` for an `Int`
literal `L` of 0 or more under `preserve_literals` only, J1 `from items`,
`let o = orders`, `inner join o on o.id == items.order_id`, `group by
o.customer` selecting `o.customer` and `sum(items.qty)`, J2 `from orders`,
`let i = items`, `left join i on i.order_id == orders.id`, `group by
orders.id` selecting `orders.id` and `sum(i.qty)`, J3 as J2 grouped by
`orders.id, orders.customer` selecting both and `sum(i.qty)`, and the
two-level route: T1 over `per_order`, J2's JOIN grouped by `orders.id,
orders.customer, orders.amount` selecting those three and
`count(i.id)`, grouped by `customer` and selecting `customer`,
`sum(amount)` and `sum(lines)`, and T2 over J3 grouped by `customer`
selecting `customer` and `sum(qty)`. Each source and definition is declared
in the selected module and read by its own name, each read and test written
plainly: a relation alias, an imported source or definition, a read
qualified by its source's name in C1 to C4, parentheses, another test,
`let`, JOIN kind, ON order, key or carrier, WHERE, HAVING, ORDER BY, LIMIT,
DISTINCT, a third level (over these sources; MC G8
above opens chains over the style page's) or another aggregate keeps
PIE-B1004 `sum_range_proof_missing`, unless the MC G6, G7 or
s03n paragraph below opens it. A `sum` there is S02's
guarded `SUM`, a nullable `Int`; a conditional sum is `COALESCE(` that
guard over `CASE WHEN TEST THEN x END`, `, 0)`, a non-null `Int`, 0 when no
row's test is True. A statement still refused reports exactly the blockers
it has without these forms.

Since `0.2.2` (MC G6), the S02 cell as G1 and G2 widen it may also read its
rows through JOINs instead of one source: the FROM reads a source of the
module by its own name, and one or more JOINs follow, each a binding `let x =
S` of a source `S` of the module (the FROM's included: a self-join), then
`inner join x on P`, `left join x on P` or `right join x on P`, before the
query's value `let`s and WHERE. The `on` `P` is a conjunction of its
top-level `and`s (parentheses count as above, a comparison chain as its
`and`s, and a relationship call as its body for its linking equalities
only): of linking equalities, one at least, each an `==` of an `Int` field
read of the joined input and one of an earlier input in either order, and,
in an `inner` or `left` JOIN only, of comparisons of a read of a non-null
`Int` field of the joined input, then `>` or `>=`, then an `Int` literal
written as a number in the `on` itself (`left join i on i.order_id ==
orders.id and i.units > 0`) or an `Int` header parameter. A sum, the other aggregates and the keys
follow G2 over fields of any input, qualified by the input's name or bare
where one input has the field (S02's own key does not, nor does a `min` of
a `SMALLINT` field, which S02's own cell alone takes, as the G1 paragraph
states), and a source may declare fields that the query never reads.
Project semantics already refuses a
`sum`, `count(x)` or `avg` over rows that a JOIN may repeat (PIE-B1003
`semantic_check_failed`) and a conditional sum over JOIN rows
(PIE-S2334). A [FULL JOIN](#mysql-project-full-join), a
CROSS JOIN, an `on` with no linking equality (`on True`, an `or` at its top,
a literal comparison alone) or with another conjunct (a `Text` equality, an
`is None` test, a literal comparison by another operator, of a nullable field
or of an earlier input, with the literal first, negative, a `def` argument or
in a relationship's body, or in a `right` JOIN, a `def` call), a JOIN of a
query or table or with no `let`, a JOIN in an upstream definition, and
HAVING, ORDER BY, LIMIT, DISTINCT, a relation alias or a
bind-safe `?` over JOIN rows keep the blockers they have without G6, object
for object. Each `sum` is the cell's guarded `SUM` over the JOIN stage's
column; the JOIN stage, the keys, the other aggregates, WHERE and GROUP BY
are the MySQL SQL of the same query with each `sum` written `max`, the guard
in place of the whole text emitted for that `max`, so J1 to J3 keep their
SQL.

Since `0.2.2` (MC G7), a conditional sum counts as a `sum` of the S02 cell
as G1 and G2 widen it, beside any number of sums, conditional sums and G2's
other aggregates, under G2's keys, WHERE and `let`s:
`sum(o.f for o in group if TEST)`, any name for `o`, the whole value of a SELECT item, whose `f` is a `BIGINT` or
`INT` field read through `o`, nullable or not, and
whose TEST is built with `not`, `and`, `or` and parentheses, to any depth,
from a read `o.b` of a `Bool` field, nullable or not, its `o.b is None`,
and `o.f > L` of a `BIGINT` or `INT` field, nullable or not, or of a GROUP
BY key of such a field read by its own name (`customer > 2`, emitted as
`o.customer > 2`), with `L` an `Int` literal written `N` or `-N` or an `Int`
header parameter, which has one `?` in each of the guard's three uses. A `def`
call anywhere in TEST counts as what it inlines to, with or without
arguments (`big(o.id)` with `def big(x: Int) -> Bool: return x > 3`, or
`o.id > three()`), and a read qualified by its source's name counts as in
the S02 cell, so C1 to C4 written with parentheses or a qualified key are
in it. Under `bind_safe_literals` a literal in TEST stays in the SQL, as an
aggregate argument's does, so such a statement with no other literal emits
its `preserve_literals` SQL. Another comparison operator, `is None` of an
`Int` field, `is not None`, two fields compared, a literal on the left, a
comparison with a `Bool` literal, literal arithmetic, a literal written
`+N` or `-(-N)`, a `SMALLINT` field compared or summed or a `SMALLINT` key
read in TEST, S02's own `SMALLINT` reads (its `SMALLINT` key, or a `count`
or `min` of a `SMALLINT` field) beside any conditional sum, an argument that
is an expression or a `let` name, the conditional count, a conditional sum
inside an expression, in a statement with a conditional sum what only G3
to G6 above open (HAVING, ORDER BY, LIMIT, DISTINCT, a relation alias, an
unread window, an imported source, an upstream, a
bind-safe `?` and a JOIN, but what the MC s03n paragraph below opens), and
everything the paragraphs above exclude keep the blockers they have without G7,
object for object: `if o.id >= 3` keeps
PIE-B1004 `sum_range_proof_missing`. Each conditional sum is
`COALESCE(` the guarded `SUM` over `CASE WHEN TEST THEN x END` `, 0)`, a
non-null `Int`: 0 when no row's test is True, error 1690 (SQLSTATE 22003)
outside signed 64 bits. Every other part of the statement, TEST included,
is the PostgreSQL SQL of the same query in MySQL's spelling, so TEST is
read with SQL's three-valued logic on both targets.

Since `0.2.2` (MC s03n), MySQL project SQL also emits S03's neighbours that the
MC G7 and G8 paragraphs above leave refused, over the S03 paragraph's sources,
names, a `table` declaration and SELECT item order aside, each statement with
exactly the items written here. First, a statement
`from orders` `group by customer` selecting `customer` and one conditional sum
`sum(o.amount for o in group if TEST)`, TEST C1's `o.flag`,
`o.flag and o.id > 3`, `o.flag or o.id > 3` or `not o.flag`, with exactly
one of: `order by customer` after the SELECT, on one line or as an
`order by:` block of that one key, over `o.flag` and
`o.flag and o.id > 3`; `orders` read through `let x = orders`, `from x`, over
`o.flag` and `o.flag or o.id > 3`; `orders` declared in another module and
imported directly from it into the selected module under its own name, the
query in that module, which imports nothing else but a `def`, over `o.flag`
and `o.flag and o.id > 3`; FROM reading, in
place of `orders`, one `query` of the selected module with no WHERE and no
GROUP BY that reads `orders` and selects exactly `customer`, `amount` and
`flag`, each by its own name, over `o.flag` and `not o.flag`; and the
HAVING line `paid >= 0`, as `having paid >= 0` or as a `having:` block of that
one line, over `o.flag`. The key, sum argument, flag and comparison field use
their declared carriers: non-null `INT`, nullable `BIGINT`, nullable `Bool` and
non-null `BIGINT` respectively.
Other fields of `orders` may have those carriers or go unread. Second, S03's T1
or T2 with exactly one of: T1 with `where lines > 0` in its second level, on
one line or as a `where:` block of that one test, a WHERE that reads the count
column of `per_order`, under `preserve` (under `bind-safe` that `0` is a
bind-safe `?`, which keeps the refusal); its
`per_order` without the `id` item, still grouped by `orders.id`;
T2's `per_order` also selecting `n = count()`, which no level reads; T1 over an
`orders` that declares one more nullable `BIGINT` field after `flag`, which no
level reads; and T2 or T1 with its `result` renamed and a
third level `result` over it, with no key and no WHERE, selecting the `sum` of
each sum column of the second level exactly once (T2's `qty`, T1's `revenue`
and `lines`). In either part, the literal `3` in TEST, the `0` of the HAVING
line and the `0` of T1's WHERE may each also be written as a call, not in
parentheses, of a `def` with no parameters that returns it, such as
`lines > zero()` with `def zero() -> Int: return 0`. That `def` may have any
body and declared return type that return the literal itself, such as a
`return` on a line of its own, `return (0)`, `return idn(0)`, a call of
another such `def` or `-> Int | None`, and it may be declared after the
query or imported, also under another name, without parentheses or through
a module that re-exports it. These spellings, which MySQL already emits in
the base statement, are admitted at the same part here: SELECT and GROUP BY
layout, such as `select customer, paid = sum(...)` on one line or a
`group by:` block, spaces inside an item, comment and blank lines, an unread
`def` or `query` or an export beside the statement, also in the module that
C-2 imports from, the quoting of a source's table name, comments among the
declarations, and at the per-order JOIN those of S03's T1 and T2, such as
`let i = (items)`. Spaces between
tokens, comments and blank lines do not count at the parts this paragraph
adds either, but for
the line breaks and spaces at the parentheses of a `sum` or `count` call
named below; nor do other integer spellings of the same value, such as
`0_3` or `00`, definition order, the import's placement and the quoting of
its path, or a space inside the call of such a `def`, such as `zero( )`: the
literals are read by value, not by spelling. The words above also admit
C-2's import without parentheses or as `source orders as orders`, and its
source exported in parentheses, `export (source orders,)`; C-3's upstream
items written `customer = customer`; the key written `customer = customer`,
or relabelled and ordered by its label, such as `c = customer` with
`order by c`; and T-1's count column under another label, which the WHERE
reads by that label.
Each `sum`, at every level, is the guarded `SUM` of the paragraphs above and
each conditional sum S03's `COALESCE(` of it `, 0)`; every other part of the
statement, the ORDER BY, the HAVING line's WHERE over the aggregation stage (as
G3 above emits HAVING), T1's second-level WHERE, the upstream stage and the
per-order JOIN included, is the MySQL SQL of the same statement with each sum
written `max`, and an alias
or an import emits the SQL of the same statement read directly. Every other
such statement keeps the blockers it has without s03n, object for object:
PIE-B1004 `sum_range_proof_missing` at the sums of the lowest
definition that holds one. Among them are every other WHERE in a level above
the per-order level or in it: one that reads a field column, such as
`where amount > 0` in T1's second level, or T2's sum or unread count; another
operator or literal, the literal first, a parenthesized test or a second test;
a header parameter in it; and one in a third level;
`order by customer desc`, `asc` written out, a parenthesized key, an ORDER BY
of the sum, of two keys or of a key that is no `INT`, and LIMIT or DISTINCT;
another HAVING line, operator or literal, a header parameter in it, or a
HAVING line on the key; an upstream with a WHERE, a GROUP BY or another item,
an item under another name such as `k = customer`, or of another module; a
source imported under another name or through a
module that re-exports it; any of these parts over another TEST, another
literal than `3`, C3 or C4, or over a subset of the items; a read of T1's
extra `orders` field, an extra field of another type, a second one or one
declared before `flag`; a fourth level, a keyed third level, or one that
skips a sum of the second level or selects another aggregate; a read of the
unread count, a `count()` in T1's per-order level, the count of the ON
field, an INNER JOIN, or a second level without one of its sums or with
another aggregate; an ORDER BY over two levels; a third level over
a statement that these changes open; two of the changes in one statement;
and everything the paragraphs above exclude. Emission and plain verification
can distinguish an explicit `asc`; a parenthesized ORDER BY key, WHERE test or
HAVING line, such as `having (paid >= 0)`; a relabelled upstream item or an
upstream written as a `let` block inside the selected query, such as
`let up:`; a `let`
that FROM does not read, a second `let`, an alias of an alias or of a `query`,
a parenthesized relation in it or a `let` in a level below the selected
definition, such as `let x = orders` beside `from orders`, `let y = x` or
`let x = (orders)`; an import beside another import or a `let`, such as
`source orders as sales`, `source items` or `relationship order_item` beside
`source orders`, or one that a level below the selected definition reads;
the alias or the import over a statement of the G7 paragraph that
this paragraph does not name, such as `if not not o.flag` or
`o.id > 3 and o.flag`; a
parenthesized part of TEST, sum argument or SELECT item, such as
`o.flag and (o.id > 3)`, `not (o.flag)`, `if ((o.flag))`,
`sum((o.amount) for o in group if o.flag)` or `paid = (sum(...))`; a call of a
`def` in place of TEST, such as `if idb(o.flag)`; a key, an item or the
argument of a `sum` without TEST read through the name of its source, its
relation or the alias, such as `group by orders.customer`,
`customer = orders.customer`, `group by x.customer` or
`sum(per_order.amount)`, or in the per-order level without its JOIN
input's name, such as `group by orders.id, customer, orders.amount` or
`customer = customer`; a line break inside a `sum` or `count` call, a space
around its argument or a comma after it, or a space inside or before the
parentheses of `count()`, such as `sum( o.amount for o in group if o.flag)`,
`sum(amount,)`, `count( )` or `count ()`; a parenthesized ON comparison or
operand of the per-order JOIN, such as `on (i.order_id == orders.id)`; and, at
the `3` in TEST, the `0` of the HAVING line and the `0` of T1's WHERE, a
parenthesized call, literal or column, such as
`lines > (zero())`, `lines > (0)` or `(lines) > 0`, a call with an argument,
such as `lines > idn(0)`, a call in place of the whole test, such as
`gt0(lines)`, and a column read through its relation's name, such as
`per_order.lines > 0`. Compiled records and the pure document retain the
underlying read for those spellings (D77.24).

<a id="mysql-project-sumint-forms"></a>
**MySQL project `sum(Int)` forms at a glance.** A signed integer
expression such as `sum(qty * 2)` can use checked arithmetic and a guarded
sum. Each step can fail on overflow. Direct field reads still have separate
rules. For example, a direct `sum` of a `SMALLINT` field alone lacks the
required proof. The following summary covers the nine S03 forms.
A statement that the G7 paragraph above opens,
such as C1 to C4 with a qualified read, a WHERE, a `count`, a carrier of
the S02 cell as G1 and G2 widen it, or C3 under `bind-safe`, or that the s03n
paragraph above opens, such as C1 with `order by customer` or T2 under a third
level, is VERIFIED too, with the SQL that paragraph states. Put the module
below as `shop.pietto` in a directory `shop`, beside the `pietto.toml` of the
[worked example](worked-example.md) and a `contract.json` with the
carriers and premises listed after the table. Then `pietto emit-sql
--project shop --all --dialect mysql --emission-contract contract.json`
reports each of its ten queries VERIFIED; `--module shop.pietto --kind query
--name c1` in place of `--all` emits one of them. Names are free: any
source, field, query or item name, `table` for `query`, and SELECT items in
any order.

```pietto
shape Order:
    id: Int
    customer: Int
    amount: Int | None
    nn: Int
    flag: Bool | None
    order_key = unique(id)

shape Item:
    id: Int
    order_id: Int
    qty: Int | None

source orders: Order = mysql.table("orders")

source items: Item = mysql.table("items")

query c1:
    from orders
    group by customer
    select:
        customer
        paid = sum(o.amount for o in group if o.flag)

query c2:
    from orders
    select:
        unpaid = sum(o.amount for o in group if not o.flag)
        unknown = sum(o.amount for o in group if o.flag is None)

query c3:
    from orders
    select:
        late = sum(o.amount for o in group if o.id > 3)

query c4:
    from orders
    group by customer
    select:
        customer
        flagged = sum(o.nn for o in group if o.flag)

query j1:
    from items
    let o = orders
    inner join o on o.id == items.order_id
    group by o.customer
    select:
        customer = o.customer
        qty = sum(items.qty)

query j2:
    from orders
    let i = items
    left join i on i.order_id == orders.id
    group by orders.id
    select:
        id = orders.id
        qty = sum(i.qty)

query j3:
    from orders
    let i = items
    left join i on i.order_id == orders.id
    group by orders.id, orders.customer
    select:
        id = orders.id
        customer = orders.customer
        qty = sum(i.qty)

query per_order:
    from orders
    let i = items
    left join i on i.order_id == orders.id
    group by orders.id, orders.customer, orders.amount
    select:
        id = orders.id
        customer = orders.customer
        amount = orders.amount
        lines = count(i.id)

query t1:
    from per_order
    group by customer
    select:
        customer
        revenue = sum(amount)
        lines = sum(lines)

query t2:
    from j3
    group by customer
    select:
        customer
        qty = sum(qty)
```

| Form | Query | Reads | `group by` | SELECT items | Each `sum` is |
| --- | --- | --- | --- | --- | --- |
| C1 | `c1` | `orders` | `customer` | `customer`, `sum(o.amount for o in group if o.flag)` | a non-null `Int`, 0 when no row's test is True |
| C2 | `c2` | `orders` | none | `sum(o.amount for o in group if not o.flag)`, `sum(o.amount for o in group if o.flag is None)` | as in C1 |
| C3 | `c3` | `orders` | none | `sum(o.amount for o in group if o.id > 3)`, any `Int` literal of 0 or more in place of `3` | as in C1 |
| C4 | `c4` | `orders` | `customer` | `customer`, `sum(o.nn for o in group if o.flag)` | as in C1 |
| J1 | `j1` | `items`, `let o = orders`, `inner join o on o.id == items.order_id` | `o.customer` | `o.customer`, `sum(items.qty)` | a nullable `Int`, NULL when every value it sums is NULL |
| J2 | `j2` | `orders`, `let i = items`, `left join i on i.order_id == orders.id` | `orders.id` | `orders.id`, `sum(i.qty)` | as in J1 |
| J3 | `j3` | as J2 | `orders.id, orders.customer` | `orders.id`, `orders.customer`, `sum(i.qty)` | as in J1 |
| T1 | `t1` | `per_order`: J2's JOIN grouped by `orders.id, orders.customer, orders.amount`, selecting those three and `count(i.id)` | `customer` | `customer`, `sum(amount)`, `sum(lines)` | as in J1 |
| T2 | `t2` | `j3`, a J3 query | `customer` | `customer`, `sum(qty)` | as in J1 |

Each `sum` is emitted as the guarded `SUM` of the paragraph above. A query
is one of the forms only under all of these conditions:

- **Items.** The emitted query selects any of its row's SELECT items, each
  at most once, one `sum` at least: `c1` without `customer` is C1 too.
  T1's `per_order` and T2's `j3` select exactly their row's items, but
  what the s03n paragraph above opens, and a statement that paragraph opens
  selects exactly the items it writes.
- **Declarations.** Each source and query is declared in the module of the
  emitted query and read by its own name. An imported source or query, a
  relation alias such as `let x = orders` read by `from x`, or a read
  qualified by its source's name in C1 to C4, such as `group by
  orders.customer`, is not one of the forms; the s03n paragraph above
  opens the alias, and the source imported directly from its module under
  its own name, for C1.
- **Spelling.** Each read and test is written as its row writes it: no
  parentheses, no other `let`, test, aggregate, group key, JOIN kind or ON
  order, and no WHERE, HAVING, ORDER BY, LIMIT, DISTINCT
  or third level, but what the MC G6 paragraph above opens for J1 to J3,
  the G7 paragraph for C1 to C4 and the s03n paragraph for C1, T1 and T2.
  In a statement that the s03n paragraph opens, the spellings it lists
  that MySQL already emits in the base statement do not count at the same
  part, nor do spaces, comments and blank lines (but the line breaks and
  spaces at the parentheses of a `sum` or `count` call that it names),
  other integer spellings of a literal's value, definition order, or the
  import's placement and path quoting; and a `def` called in place of a
  literal may have any body and declared return type that return the
  literal itself.
- **Shapes.** `Order` declares `unique(id)`; without it, `check --project`
  reports PIE-S2333 at J1, J2, J3 and `per_order`, whose aggregates may read
  rows the JOIN repeats. J1 to T2 need both sources with exactly the fields
  of the example, in its order, as their JOIN carries every field, but J1
  to J3 admit others under the MC G6 paragraph above and T1 one more
  nullable `BIGINT` field of `orders` after `flag`, which no level reads,
  under the s03n paragraph; C1 to C4
  need only the fields they read, and admit others.
- **Carriers.** Each field's `representation` in `contract.json` is exactly
  the one below. Another `storage`, nullability or `domain`, such as an
  `int_range` from `"0"` for `amount`, is not one of the forms; the MC G6
  paragraph above may still open such a statement for J1 to J3 and the G7
  paragraph for C1 to C4.

| Fields | `storage` | `nullable` | `domain` |
| --- | --- | --- | --- |
| `orders.id`, `orders.nn`, `items.id`, `items.order_id` | `my_bigint` | `false` | `int_range` from `"-9223372036854775808"` to `"9223372036854775807"` |
| `orders.amount`, `items.qty` | `my_bigint` | `true` | the same `int_range` |
| `orders.customer` | `my_int` | `false` | `int_range` from `"-2147483648"` to `"2147483647"` |
| `orders.flag` | `my_bool01` | `true` | `bool01` |

- **Literal policy.** C3 is a form under the default `--literal-policy
  preserve`; under `bind-safe` the G7 cell keeps its literal in the SQL and
  emits the same SQL. The other eight hold no literal and are unchanged.
- **Premises.** Each source's `relation` is `{"namespace": "<its MySQL
  database>", "name": "orders"}` (`"items"` for `items`): it needs a
  `namespace`, though `mysql.table("orders")` names no database. Each
  source has the premises `row_domain_matches` and `read_only_object`,
  both `true`, and `environment` declares the three statement premises
  below. The forms hold no placeholder, so they need no
  `parameter_protocol`. The `target` is `{"family": "mysql", "release":
  "8.4.13"}`; the [MySQL contract example](project-package.md#emission-contract-values)
  shows the rest of the file.

```json
{
  "environment": [
    {"key": "client_encoding", "scope": "statement", "value": "utf8mb4"},
    {"key": "operator_environment", "scope": "statement", "value": "builtin_only"},
    {"key": "identifier_case", "scope": "statement", "value": "lower_case_table_names=0"}
  ]
}
```

A query is a form only over a contract that declares that `identifier_case`.
With the key missing or with another value, such as `"quoted_exact"` or
`"lower_case_table_names=1"`, each of the ten queries is BLOCKED (exit 1).
A query with a `sum` reports the PIE-B1004
`sum_range_proof_missing` blockers it has outside the forms,
at the SELECT item of each sum (T2's at that of `j3`), and its list ends
with PIE-B1004 `identifier_case_premise_missing` for a missing key or
PIE-B1005 `identifier_case_premise_mismatch` for another value. That
last blocker has no source location, and its suggestion names the value
to declare. Declaring that value is the whole fix: the query is then
VERIFIED, without its sum blockers. `per_order`, which holds no sum,
reports only the premise's blocker.

Other direct MySQL project `sum` reads of an `Int`, outside these forms, S02's
cell as G1 to G7 widen it, G8's chains of levels and s03n's conditional
and two- or three-level forms, are BLOCKED with PIE-B1004
`sum_range_proof_missing`.
MySQL sums a `BIGINT` as a `DECIMAL`. An unguarded `CAST(... AS SIGNED)`
could clamp an out-of-range sum. A plain `sum(amount)`
shows it: without its last line, the query below over the module's `orders`
is S02's cell with G3's ORDER BY and VERIFIED; with `limit 2` after an ORDER
BY whose first key is no aggregate it is BLOCKED with that one blocker, at
`total = sum(amount)`.

```text
query totals:
    from orders
    group by customer
    select:
        customer
        total = sum(amount)
    order by customer
    limit 2
```

G6 admits J2 with `inner join`. The s03n forms admit T2 over a `j3`
that also selects an unread `n = count()`. For a blocked sum, compare
the query with the admitted forms above or emit it with `--dialect postgres`
and a PostgreSQL contract.

PostgreSQL project `sum` of a direct qualified `Decimal(p, s)` field uses
`CAST(SUM(x) AS pg_catalog.numeric(p + 19, s))` when `p + 19 <= 65`.
The cast checks the result and raises SQLSTATE 22003 on overflow.

MySQL project SQL emits native `SUM(x)` for a single direct Decimal field
of one source when the query or table selects that aggregate alone over
the whole source. It takes no other clauses or intermediate relations, and
no read of a header parameter has a place in it; the query may declare one.
The input is `Decimal(p, s)`, nullable or non-null, with
`p <= 43` and `s <= min(p, 30)`. The result is `Decimal(p + 22, s) | None`,
NULL for an empty source or all NULL values. For example, the result here
is `Decimal(34, 2) | None`.

```pietto
shape Order:
    id: Int
    amount: Decimal(12, 2) | None
    order_key = unique(id)

source orders: Order = mysql.table("orders")

query revenue:
    from orders
    select total = sum(amount)
```

The source must declare a single-field unique key on a non-null `Int`.
That key allows at most 2^64 rows. In units of the last decimal place,
every partial sum has magnitude at most `2^64 * (10^p - 1)`, below
`10^(p + 20)` in any order. The native result's `p + 22` digits fit the
65-digit project limit. This proof relies on the declared key even for
a view. As for other statements without a JOIN, `verify_keys=True`
[does not scan the data](execution.md#declared-key-verification).

In PostgreSQL and MySQL projects, other Decimal sum shapes and Decimal
averages keep PIE-B1004 `decimal_aggregate_range_proof_missing`. Both targets
emit `sum` and `avg` of a finite `Float` as [Float totals](#float-totals),
with the R13 evidence `target_checked_binary64_overflow` and, for PostgreSQL's
`avg`, also `target_checked_binary64_underflow`. Project SQL on both targets
also emits `count` and `count_distinct` of a `Text`, `Bool`, `Float` or
`Decimal` value and `min` and `max` of a `Float` or `Decimal` value, under the
GROUP BY key law (`-0.0` and `0.0` are one distinct value; an extreme of equal
values may be either member). MySQL requires a single finite DOUBLE for a
Float distinct count, so a project `count_distinct(x, y)` with a Float remains
unsupported there.
The [window rules](#windows) specify which direct fields also support `count`,
`min` and `max` in a frame.

Over a single input of known shape, grouped and whole-relation projections
can take the `min` or `max` of the same numeric row arithmetic as `sum` and
`avg`. For example, `min(qty + 1)` and `max(price * qty)` compute the expression
per row before taking the extreme. The argument needs a field after any
local bindings expand. It can use signs, addition, subtraction and
multiplication. Literal operands require an `Int` or `Float` result.
The extreme is nullable. Windows, JOIN inputs and open rows retain their
argument rules. SQL generation still checks target arithmetic and ranges.

In EXPLICIT_MODULES projects `min` and `max` also accept one row `let` name.
The result keeps the value's proven range while admitting NULL. With JOIN inputs the argument reads the exact JOIN-side
fields of that value; `min` and `max` need no fan-out proof, over a field or a
value that reads no joined field, such as `level = 3` or a header parameter. A single
file accepts a `let` name of an `Int`, `Float`, `Decimal`, `Date` or
`Timestamp` value as the whole argument of `min` or `max` too, as a project
does, and inlines the value (PL.48 (3)). For `qty: Int` in a single
PostgreSQL file, `max(w)` after `let w = qty * 2` emits
`MAX((CAST("qty" AS bigint) * 2))`, as does `max(qty * 2)` over one known input.
`max(w)` with `w = 3` is accepted (PostgreSQL's
`MAX(CAST(3 AS bigint))`), although `max(3)` is PIE-S2315, and `min(w)` after
`let w = day if open else None` for a `Date` field `day` is
`MIN((CASE WHEN "open" THEN "day" ELSE NULL END))`.
`max(w) window(order by id)` after `let w = qty` is PIE-S2104 in a single
file and in an EXPLICIT_MODULES project. Over an input row of known shape a
single file still refuses `max(w)` with `w = z` for a field `z` of unknown
type (such as `z = None` in the relation it reads) with PIE-S2315, although
`max(z)` is accepted.
Beside PIE-S2315 the argument reports the errors of its bindings and
the other errors of the argument written in place, such as PIE-S2395 for a
`def` argument that does not fit (`max(f(w))` with `w = status` reports both,
although `max(f(status))` is PIE-S2395 alone). With each name's value written
in place, an argument of a known type that `min` or `max` refuses is PIE-S2314
instead (`max(w)` with `w = status`, as `max(status)`), and one whose value
reads an unknown name, a binding that reads itself or a name that PIE-S2329
refused reports only the errors of those bindings (PIE-S2102, PIE-S2330,
PIE-S2329), as `max(nosuch)` does. Over an input row of unknown shape, such as
a source without a shape or a relation that reads one, a local `let` name is
not an input field in this argument: `max(w)` with `w = 3` reports PIE-S2102
`Unknown field: w`, as `min(v)` with `v = x` reports it for `v`. A direct input
field such as `max(x)` still passes `check` there, and `emit-sql` refuses it
with PIE-B1000.
`count_distinct` includes direct fields and the bounded Text lower/trim chain.
Literal-only and arbitrary expression widening remain fail closed unless a
current retained contract says otherwise.

`count_distinct(a, b, ...)` with two or more arguments counts the distinct
tuples of its arguments among the rows in which none of them is None, as
`count_distinct(x)` does not count None (pandas
`DataFrame.value_counts(dropna=True)`, MySQL `COUNT(DISTINCT a, b)`; polars
`n_unique` would count null as a value). It is an `Int`, never None, and 0
when no row has every field. Each argument is a different direct field, or a
`let:` name of one, of a type that `count_distinct(x)` takes (`Bool`, `Int`,
`Float`, `Decimal`, `Text`, `Date`, `Timestamp`, `UUID`); fields may come from
different JOIN inputs, and no fan-out proof is needed, as a repeated row only
repeats a tuple already counted. Two tuples are the same when each field is
`count_distinct(x)`'s same value: `-0.0` and `0.0` are one value, `Decimal`
`1.0` and `1.00` one value, and Text compares under the target's equality
(PostgreSQL `COLLATE "C"`, MySQL `utf8mb4_0900_bin`, both NO PAD). The
refusals are reported at the argument: a field written twice (also through a
`let:` name of it, or once bare and once qualified by its binding,
`count_distinct(pot, sales.pot)`) is PIE-S2104 ``Invalid arguments for
aggregate count_distinct: a is written twice; write `count_distinct(a)` ``,
an argument that is not a direct field (`count_distinct(lower(a), b)`, a
computed `let:`, `None`) is PIE-S2315, and a type `count_distinct(x)` refuses
(an enum) is PIE-S2314. `count_distinct()` is PIE-S2309 `... expects at least
1 argument, got 0`. To count distinct computed values, compute them in one
query and count them in a query that reads it (`let` is not enough: a
computed `let:` is an expression argument).

PostgreSQL emits it as one anonymous record:
`COUNT(DISTINCT CASE WHEN "a" IS NOT NULL AND "b" IS NOT NULL THEN ROW("a", "b") END)`,
in a single file and in a `schema_version = 2` project (each field under the
R13 law of `count_distinct(x)`: on PostgreSQL also `Text`, `Bool`, `Float`
and `Decimal` fields under the GROUP BY key law), also over JOIN rows.
Without the `CASE`, `COUNT(DISTINCT (a, b))` would count a row such as
`(NULL, 'x')`, which MySQL skips. Single-file MySQL emits MySQL's own
`COUNT(DISTINCT a, b)`, which skips a row in which any field is NULL, and
writes a `Float` field `x` as `x + 0e0`, so that `-0.0` and `0.0` count as one
value ([MySQL's `Float` keys](#mysql-float-keys)). MySQL projects emit
`COUNT(DISTINCT a, b)` for direct signed
`Int`, `Bool` and `Text` fields. Each text field must be a `VARCHAR` or `CHAR`
column in `utf8mb4_0900_bin` and NO PAD, so `'ab'` and `'ab '` count as two in a
`VARCHAR` column; a `CHAR` column holds [no text that ends in a space](#text-values).
Other tuple members such as Float and Decimal are refused with PIE-B1003
`count_distinct_tuple_not_admitted`. A
`schema_version = 1` project refuses it with PIE-S2334
(``count_distinct(a, b, ...): a schema_version = 1
project has no count_distinct of several columns in the current syntax; set
schema_version = 2 to check it.``). It is no window aggregate (PIE-S2103
``Aggregate window functions are not implemented: count_distinct; ...``,
unchanged).

`nunique(x)` and `n_unique(x)`, in any letter case, are PIE-S2103 with the
hint ``write `count_distinct(x)`, which does not count None (polars
`n_unique` counts null as a value; pandas `nunique()` skips it by default);
for several columns `count_distinct(a, b)` ``, also as the JSON
`suggestion`. `count(distinct a, b)` keeps PIE-P1000; its hint reads ``Write
`count_distinct(x)` for COUNT(DISTINCT x), or `count_distinct(x, y)` for
several columns.`` `count_distinct((a, b))` and `len(set((o.a, o.b) for o in
group))` keep PIE-P1000 at the comma, with the hint ``Write
`count_distinct(a, b)` for the distinct combinations of several columns.``;
an unknown `set` call (any case) keeps PIE-S2103 and adds ``; write
`count_distinct(a, b)` for the number of distinct combinations of several
columns, `count_distinct(x)` for one``, also as the JSON `suggestion`.

In project SQL an admitted expression argument (`sum(qty * 2)`,
`count(lower(label))`) is emitted inside the aggregate by the same rules as a
`let` in the ordinary case. For example, `sum(qty * 2)` has the same
admission and blockers as `let t = qty * 2` with `sum(t)`. A MySQL `count` of
a `Float` operation computes it on
[every row that it counts](#mysql-float-arithmetic-cell). PostgreSQL and MySQL both allow a scalar call in
an aggregate argument over JOIN rows. For example, `count(lower(r.label))`
counts the non-null results of the call, and so does a joined
`let t = lower(r.label)` with `count(t)`. MySQL checks signed integer
operations inside the aggregate by the same rules as row arithmetic.

The argument of `sum` and `avg`, once `let` names and `def` calls are
written in place, is a field, or fields joined by `+`, `-`, `*` and unary
signs, of an `Int`, `Float` or `Decimal` type; a number literal (or an `Int`
or `Float` parameter) may join them only where the result is `Int` or
`Float`. Outside a window, every other argument of a numeric type is
PIE-S2315, whose message states this rule; an argument of another type, such
as `sum(day)` or `sum(lower(name))`, is PIE-S2314, and an aggregate window
keeps its own argument rules: `sum(p * 2) window(...)` of a `Decimal` `p` is
PIE-S2104, in a single file and a project, and a project's window aggregate
takes only a direct field, so there `sum(qty * 2) window(...)` of an `Int`
`qty` is PIE-S2103.
So with `Decimal` fields `p` and `d`, `sum(p * (1 - d))` is PIE-S2315, and
each of these passes `check` instead: the same algebra over fields alone,
`sum(p - p * d)`; a `def` over the fields, `def net(p: Decimal, d: Decimal)
-> Decimal: return p - p * d` with `sum(net(p, d))`; or `rev = p * (1 - d)`
selected in one query and `sum(rev)` in another that reads it with `from`.
Single files emit all three; PostgreSQL projects emit the third, DuckDB
projects the first two (the third is PIE-B1003 `aggregate_not_admitted`), and
the other forms in a project are PIE-B1004
`decimal_aggregate_range_proof_missing`. The message names the first two
ways only for such algebra; for another argument with a type, such as
`sum(qty / 2)` or `sum(len(name) * 2)`, it names the staged column alone,
and it reads a `let` name in the argument as its value, so `let t = price /
qty` with `avg(t)` gets the message of `avg(price / qty)`. An argument whose
`/` reads a `Decimal` has no result type, so neither it nor a column that
stages it can be summed or averaged yet, and its PIE-S2315 says so. Another
argument without a type, such as `sum(f / 2 * p)` of a `Float` `f` and a
`Decimal` `p`, gets the cause that PIE-S2105 names outside an aggregate, and
the message says that no sum of it exists yet. A
generator's conditional sum adds an `Int` field (PIE-S2314 otherwise); for a
`Float` or `Decimal` one, select `v = x if test else None` in one query and
`sum(v)` in another that reads it, which skips the None rows. PIE-S2315
names that staged column for `sum(x if test else None)` of any type, also
over a source without a shape, where a generator reads no field
(PIE-S2334), since a MySQL single file emits no generator sum of a field
(`sum(o.v for o in group if ...)`; a conditional count, `sum(1 for o in
group if ...)`, it emits); a conditional with another `else`, such as
`sum(qty if test else 0)` of an `Int` or `Decimal` `qty`, stages as written,
since a sum of only zeros is 0 where a sum of only None rows is None. A `Float`
`x if test else 0` has no type, since its branches differ, so it has no way
past PIE-S2315 as written; written `x if test else 0.0` it has a type and
stages.

Single-file `emit-sql` renders `sum` without a cast except for PostgreSQL
`sum(Int)`, which emits the checked `int8` input and result casts above, and
for a `Decimal`. The first's
result is a nullable signed-64-bit `Int`; a sum outside that range, including
one over a physical `bigint` column, fails with SQLSTATE 22003 rather than
returning an exact out-of-range `numeric`. PostgreSQL may raise that error
while planning or execution; Pietto makes no error-timing guarantee. In a
single file `sum(x)` of a `Decimal(p, s)` is a nullable `Decimal(p + 19, s)`
of at most 38 digits, or `p` when that is more
([Decimal results](#decimal-results)): `sum(amount)` over a `Decimal(12, 2)` is
`CAST(SUM("amount") AS pg_catalog.numeric(31, 2))`. Where 19 more digits do not
fit, a wider total fails the statement with SQLSTATE 22003, on MySQL by the
conversion that a computed `Decimal` has. `sum` over a bare `Decimal` remains
target-native, and MySQL `sum(Int)` remains its target-native DECIMAL form. `avg` remains without a cast except over `Int`. A
`sum` or `avg` of a `Float` is a [Float total](#float-totals). A MySQL `avg`
of a `Decimal`, like a MySQL division with a `Decimal` operand, keeps
`div_precision_increment` more decimal places than its argument: 4 by default,
so the average of `0.01`, `0.01` and `0.02` is `0.013333` where PostgreSQL
gives `0.01333333333333333333`. `SET SESSION div_precision_increment = 18`
gives PostgreSQL's 20 places here. A larger setting, up to 30, can give a
wrong value: MySQL keeps at most 65 digits of an average that it stores (over
a window, or in a CTE, a derived table or a UNION ALL) and clamps a larger one
without an error. Values with at most 35 digits before the point are safe at
every setting; for others the setting and their digits together must not pass
65, so it is at most 27 for a `Decimal(38, 2)`. A division that MySQL stores
counts the divisor's decimal places too. A sum or an average of such averages
or quotients needs those digits within 46, also for values with fewer digits
before the point: a setting of 18 then needs values of at most 28 digits, and a
`Decimal(38, 2)` a setting of at most 8. The `mysql_rows` route sets only the
session's time zone and transaction, so it runs with the server's setting.
`avg(Int)` is a `Float` average on both targets: as in project SQL, its
argument is cast before averaging (PostgreSQL `AVG(CAST(x AS double
precision))`, MySQL `AVG(CAST(x AS DOUBLE))`), so the target returns a
binary64 average instead of its own decimal one. The target adds the values in
the order in which it reads the rows, so an average of values beyond 2⁵³ can
differ between the targets and between two runs.

MySQL keeps a `DECIMAL` that it stores in at most 65 digits and clamps a
larger one without an error: the running total of a grouped `SUM` or `AVG`, a
window `SUM`, a `SUM` that a CTE, a derived table or a UNION ALL holds, and an
`AVG`, which has 4 more decimal places than its values. Fewer than 2^63 values
of at most 46 digits always sum within 65, and an average of values of at most
61 digits stays within it. These limits, and those below, hold for the default
`div_precision_increment` of 4, since Pietto does not see the session's: at a
setting of `n` a stored average needs values of at most 65 - `n` digits, and a
`sum` or `avg` of averages needs averages of values of at most 46 - `n`. So a
single-file MySQL `sum` of a `Decimal` whose argument has more than 46 digits,
with or without `group by` and over a window, and a grouped `avg` of one are
refused with PIE-B1000, as are an `avg` without `group by` and a window `avg`
of one with more than 61 digits, and a statement that reads a relation with
such a sum or average. A computed `Decimal` has no more digits than its
[type](numeric-types.md#computing-with-money), since its SQL fails for a value
past it: so `sum(price * (1 - discount) * (1 + tax))` over `Decimal(15, 2)`
fields adds values of at most 38 digits. Where that type is not known, the value
itself reads a `sum` of `Int` values or the count below gives fewer digits, the
count holds; a column of an earlier relation has the digits of its type.
The argument has the `p` digits of a `Decimal(p, s)`
field, also through a type alias, 19 for an `Int` field, another `Int` call
such as `len`, an `Int` `/`, which MySQL writes as `DIV`, and a rank such as
`rank()`, and as many as an integer literal writes. `a * b` has the digits of
both sides, `a + b` and `a - b` one more than the wider integer part plus the
larger scale, and `a % b` the narrower integer part plus the larger scale. An
`Int` `+`, `-` or `*` counts at most 19, unless it reads a `sum` of `Int` values:
over `BIGINT` columns MySQL fails past 64 bits. Over a view's `DECIMAL` columns, which do
not, a `sum` that MySQL clamped fails as one past its type, and a grouped `avg` adds
values of at most 57 digits, so that it needs 10^8 rows or more to clamp a total. A
`coalesce`, a conditional, and a `lag` or `lead` with its default have the
widest integer part plus the largest scale of their values, where `None` adds
nothing. A unary `-`, `abs`, `nullif`, `first_value`, `last_value` and
`nth_value` have the digits of their (first) value, and `round(x, n)` keeps
those of `x` when `n` is at least its scale, else it has one more integer
digit at scale `n`, or 0 for a negative `n`. A column of another relation has
the digits of the expression that writes it, where a `sum` has 19 more than
its argument, an `avg` 4 more digits and scale, as MySQL's default
`div_precision_increment` gives it, a `min` or `max` those of its argument,
and a `count`, also `count_distinct(a, b)` and `sum(1 for o in group if t)`,
19. A window `sum` over grouped rows of a grouped `sum` counts that sum's
argument instead, since its totals are sums of rows. A bare `Decimal` field
declares no digits and adds none: a sum or average of a value that reads one,
such as `coalesce(plain, a)`, is refused when the rest of the value already
passes these limits, as for a `Decimal(60, 0)` field `a`, and otherwise keeps
its SQL. MySQL still clamps such a sum or average where the digits or the
decimal places of the bare field's column make the value pass them, as
`coalesce(plain, a)` does for a `Decimal(46, 0)` field `a` when the column of
`plain` is a `DECIMAL(25, 15)`. A sum or average of a value of any other kind
is refused with PIE-B1000.

`stddev(x)` and `variance(x)` are the sample standard deviation and variance,
as Python's `statistics.stdev` and `statistics.variance` (pandas `std()` and
`var()`); `pstdev(x)` and `pvariance(x)` are the population standard deviation
and variance, as `statistics.pstdev` and `statistics.pvariance` (numpy `std`
and `var`). Each reads the non-None values of one direct `Int` or `Float` field
(or an alias of either). Its result is a nullable `Float`: `stddev` and
`variance` are None for fewer than two values, `pstdev` and `pvariance` are
None for no value and 0.0 for one, where Python raises; an empty or all-None
input gives None. Any other argument type, `Decimal` included, is PIE-S2314
(`expects Int or Float field argument`); an expression, a literal or a `let`
name is PIE-S2315 in a single file and in a project (where `min` and `max` take
a `let` name and these four do not). The four take the positions of the other
non-window aggregates; in a window each is PIE-S2103 with the suffix `window
aggregates are sum, count, avg, min and max`, in a single file and in a
project, and without the suffix where the relation admits no such window (a
hidden QUALIFY window in a query with aggregates and no GROUP BY). Over JOIN
rows they read the rows a JOIN repeats, as `sum` does (PIE-S2381), and skip
the rows a LEFT JOIN keeps without a match. A `schema_version = 1` project
checks them as it checks `stddev`.

PostgreSQL emits `variance` as `CAST(VAR_SAMP(x) AS double precision)`,
`pvariance` as `CAST(VAR_POP(x) AS double precision)`, `stddev` as
`SQRT(CAST(VAR_SAMP(x) AS double precision))` and `pstdev` as
`SQRT(CAST(VAR_POP(x) AS double precision))` in a single file, with
`pg_catalog.float8` in place of `double precision` in a project; the argument
is never cast. The variance of an integer is computed in `numeric` from exact
sums, divided once at a result scale of at least 17 significant digits, and
rounded once to binary64 by the cast, and the square root rounds correctly:
`variance` and `pvariance` of an `Int` are within ε·v of Python's
`statistics.variance` and `statistics.pvariance` (ε = 2^-52), and `stddev`
and `pstdev` within 2·ε·s of `statistics.stdev` and `statistics.pstdev`.
`STDDEV_SAMP(int8)` and `STDDEV_POP(int8)` are never emitted, as they round
the `numeric` square root before the cast. A `Float` variance is accumulated
in binary64, and its error grows with the number of values n and with their
magnitude over their spread: with s the true deviation and r the root mean
square of the values, a deviation is within 4·ε·s + 8·n·ε·r of the true one
and a variance within about 2·s times that, a relative error of about
16·n·ε·r/s (bounds measured on PostgreSQL 18.6 and MySQL 8.4 by a
two-database differential); a variance below about 1e-322 or a deviation
below about 1e-161 may be 0, and the sign of a zero is unspecified. When the
accumulated sum of squares overflows (about |x| > 1e154), PostgreSQL fails
the statement with SQLSTATE 22003 instead of returning a value, also where
the true result is finite.

Single-file MySQL emits `STDDEV_SAMP(x)`, `VAR_SAMP(x)`, `VAR_POP(x)` and
`STDDEV_POP(x)` for a `Float`. An `Int` argument is refused with PIE-B1000
(`MySQL aggregate stddev of an Int argument is not supported`; `variance`,
`pvariance` and `pstdev` name themselves and add `; emit with --dialect
postgres`): MySQL computes an integer variance in DOUBLE. Pietto never emits
`STD`, `STDDEV` or `VARIANCE`, which are the population forms on MySQL and the
sample forms on PostgreSQL. `var`, `std`, `VARIANCE` and `STDDEV` are
PIE-S2103 with a hint that names both the sample and the population form, as
pandas and numpy, and PostgreSQL and MySQL, disagree on them; `var_samp`,
`var_pop`, `stddev_pop`, `pstddev` and `statistics.variance`,
`statistics.pvariance` and `statistics.pstdev` are PIE-S2103 with a hint that
names the one Pietto form, and `PVARIANCE` or `PSTDEV` one that says to write
it in lowercase; each of these hints is also the JSON `suggestion`.
`stddev(x, ddof=0)` is PIE-P1000: there are no keyword arguments. A `def
stddev`, `def variance`, `def pvariance` or `def pstdev` is PIE-S2398, as a
`def` named after any other aggregate is; its suggestion says to rename the
def. Semantic Metadata Artifact v1 lists none of the four, as it lists no
`string_agg`.

MySQL project SQL uses the same four uncast functions for a direct field
of type `Float` or `Float | None` stored as finite DOUBLE. They can share a
projection, follow a filter and operate on groups. The sample forms need
at least two non-null inputs. The population forms need one. Their R13
evidence is `target_checked_binary64_overflow`. MySQL 8.4 fails with
SQLSTATE 22003 if its sum of squares overflows. An `Int` argument remains
unsupported. For example, the integers 9007199254740992 and 9007199254740993
have sample variance 0.5, yet their DOUBLE images coincide.

`median(x)` and `quantile(x, q)` are the interpolated median and quantile of
the non-None values of one direct `Int` or `Float` field (or an alias of
either), as pandas' `Series.median()` and `Series.quantile(q)` with its default
`linear` method. `median(x)` is `quantile(x, 0.5)`. Each value is taken as its
Float (binary64) image; with `v` the sorted images, `n` their count and
`p = q * (n - 1)`, the result is `v[p]` when `p` is whole and otherwise
`lo + (p - floor(p)) * (hi - lo)` in binary64, with `lo` and `hi` the values
at `floor(p)` and `ceil(p)`. The result is a nullable `Float`: an empty or
all-None input gives None, where Python raises. Because an `Int` is taken as
its Float image, values beyond 2^53 may round first: the median of the signed
64-bit extremes `-9223372036854775808` and `9223372036854775807` is `0.0`, as
pandas gives, where `statistics.median` of the exact integers gives `-0.5`; the
interpolation may differ from pandas in the last binary64 digit for `q` at or
above 0.5, where numpy writes `hi - (hi - lo) * (1 - f)`. Between two Floats
more than the largest Float apart (about 1.8e308) the interpolation is an
infinity, without an error.

`q` is a Float literal from 0.0 to 1.0 written in the call, such as `0.9` for
the 90th percentile; any other second argument is PIE-S2104, at that argument
(`q 1.5 is outside 0.0 to 1.0` for a Float literal out of range, `q must be a
Float literal from 0.0 to 1.0, written in the call` for an Int literal, a
signed literal, a field, a `let` name or an expression). A
[header parameter](#query-header-parameters-in-explicit-module-projects) declared
`Float` also gives `q`: on PostgreSQL a binding outside 0.0 to 1.0 is refused, and
SQLite refuses the value when the statement reads a row. DuckDB takes only the
literal `0.5`. Any other argument type, `Decimal`, `Date` and `Timestamp` included, is PIE-S2314 (`expects Int or
Float field argument`). In a single file or explicit module, a `let` chain
may rename the value field. After `let v = orders.amount` and `let w = v`,
`median(w)` and `quantile(w, 0.9)` read that same field. A computation,
including `let w = amount + 1`, still gives PIE-S2315. To aggregate a
computed value, project it as a field in an earlier query.
`median` and `quantile` take the
positions of the other non-window aggregates: an aliased select item, which
HAVING reads by its alias (a direct call in HAVING is PIE-S2308); in a
window they are PIE-S2103, as `stddev` is. Over JOIN rows they read the rows a
JOIN repeats, as `sum` does (PIE-S2381), and skip the rows a LEFT JOIN keeps
without a match.

PostgreSQL emits `median(x)` as
`PERCENTILE_CONT(0.5) WITHIN GROUP (ORDER BY x)` and `quantile(x, q)` with `q`
in place of `0.5`; an `Int` argument is cast first, `CAST(x AS double
precision)` in a single file and `CAST(x AS pg_catalog.float8)` in a project,
where the fraction of a `quantile` is the anchored literal
`CAST('0.9' AS pg_catalog.float8)` under either literal policy. Pietto never
emits `PERCENTILE_DISC`. MySQL has no interpolated percentile: a single file is
refused with PIE-B1000 (`MySQL aggregate median is not supported: MySQL has no
interpolated percentile; emit this relation for PostgreSQL`), a project with
PIE-B1003 `quantile_not_admitted`. A `Decimal` median is not
available: PostgreSQL's `percentile_cont` has no `numeric` form and would take
a `Decimal` as a Float. The ordered-set spelling `percentile_cont(0.5) within
group (order by x)` is PIE-P1000 at `within`, with a hint naming `quantile`
and `median`; `percentile_cont`, `percentile`, `percentile_approx`,
`approx_percentile` and `percentile_disc` calls are PIE-S2103 with a hint. A
`def median` or `def quantile` is PIE-S2398 with a rename suggestion. Semantic
Metadata Artifact v1 lists neither aggregate, as it lists no `stddev`.
`any` and `all` are built-in names too: a `def any` or `def all` is
PIE-S2398 with a rename suggestion, so `any(x)` and `all(x)` never call a
`def` and their PIE-S2103 hints (``write `any(o.x for o in group)` ``) are
never wrong.

`first(x, order by k1 [desc], k2 [desc], ...)` is the value of one direct field
`x` at the first member row of the group in that order, and `last(...)` the value
at the last row: Python's `sorted(group, key=lambda r: (r.k1, r.k2))[0].x` and
`[-1]`, for keys that are not `Text` (a `Text` key orders by the target collation,
as a relation ORDER BY does, which may change which row is first but never whether
one is). The internal `order by` is required, written as `string_agg` writes it.
Pietto never picks one of several tied rows, so the order must be total, and is
proven so statically:

1. every key is a direct field of the FROM input, bare or qualified (a `let` name
   whose value is a field reads as that field);
2. no key is None on a member row: its type has no `| None`, or a top-level `and`
   conjunct of the query's `where` tests it with `is not None` (bare, qualified or
   through a `let` name), which drops every row whose key is None before any group
   forms. The type of the key does not change; only this rule reads the conjunct,
   as PIE-S2384 does. An `or`, a test under `not`, a `having` or another query's
   `where` is no proof;
3. the order ends in a unique key: the keys, together with the GROUP BY keys that
   are direct fields of the input and never None by rule 2, cover every field of
   one `unique(...)` of the FROM source's shape. Since every key is a direct field
   that is never None, a key written after a complete unique key is admitted and
   never changes the order (`order by id, sold_at`). A computed GROUP BY key never
   counts, nor does a key that may be None (SQL unique keys admit repeated NULLs).
   Only the FROM source's declared keys are read: over a table or query input, and
   in a project over VALUES, a set, a table function or a graph walk, the order is
   refused with a hint to read the source, and over a source without a
   shape, whose fields are not known, with a hint to give it a shape with a
   `unique(...)` key.

A None `x` at the chosen row is the result: the value is never skipped (SQL
`FIRST_VALUE`, pandas `nth(0)`; pandas `GroupBy.first()` skips None and is not this
one). `x` is one direct field (or a `let` name of one) of type `Int`, `Decimal`,
`Float`, `Text`, `Bool`, `Date`, `Timestamp` or `UUID`; an enum or any other type
is PIE-S2314 and an expression PIE-S2315. The result has the field's type and may
be None when the field may be, or when the query has no GROUP BY (an empty input
gives None); under GROUP BY each group has a row, so the result of a non-None field
is never None. `first` and `last` take the positions of the other non-window
aggregates (an aliased select item; elsewhere PIE-S2308). A key that is not a
direct field, may be None, or leaves the order without a unique key is PIE-S2104
at the first key that fails (the last rule at the call), each with a hint that is
also the JSON `suggestion`; a call without `order by` is PIE-S2104 ``expected ORDER
BY key; a group's rows have no order: write `first(x, order by k, id)` ``. A
generator argument (`first(o.x for o in group)`) is PIE-S2334 ``first takes no
generator; write `first(x, order by k, id)` ``, and over JOIN rows the call is
PIE-S2334 ``first over JOIN rows is not available yet; select `rn = row_number()
window(partition by ... order by ...)` with the group keys and its order, which must
end in fields that together are unique in each group, then keep the rows with
`rn == 1` in another query that reads this one with `from` `` (`last`: `its order
reversed`). No check proves the order of that `row_number()`: the target numbers rows
of a group that tie in any order. A call with an error inside it, such as
an unknown field of a key, reports that error alone, in a single file and a project
alike. With a `window`, an internal `order by` is the one PIE-S2104 ``Internal ORDER
BY is not supported in a window; for one value per group, drop the `window(...)` ``,
and `first(x) window(...)` without one is PIE-S2103 `Aggregate window functions are
not implemented: first; ...`; for one value of a row's window, `first_value(x)
window(...)` is the window function. An internal `order by` on any other call is
PIE-S2104 `Internal ORDER BY is only supported by string_agg, first and last`.

`unique(...)` is a trusted declaration that Pietto checks against the data
only in an execution attempt of a statement that joins sources and
aggregates, on `sqlite_file`, `duckdb_arrow`, and the PostgreSQL and MySQL
routes with `verify_keys=True` ([Declared-key verification](execution.md#declared-key-verification)):
elsewhere, over rows that break it, PostgreSQL returns the value of one of
the tied rows, silently, as for an asof JOIN. `ARRAY_AGG` collects the group's values per item,
so the memory of a `first` or `last` is linear in the group.

PostgreSQL emits `first(x, order by k, id)` as
`(ARRAY_AGG(x ORDER BY k ASC, id ASC))[1]` and `last` with every key direction
flipped, `(ARRAY_AGG(x ORDER BY k DESC, id DESC))[1]`; since no key is None, NULL
placement never enters, and `ARRAY_AGG` keeps a None value and is NULL over no row.
A schema_version = 2 project checks the same rules and emits the same shape
(`spelling` `ARRAY_AGG`). A MySQL single file is refused with PIE-B1000 (`MySQL
has no ordered first or last yet; emit with --dialect postgres`). A MySQL
project (since `0.1.12`, Phase77 S13) emits SQL only in the forms below and
refuses every other `first` and `last` with PIE-B1003 `first_last_not_admitted`.
A schema_version = 1 project has no `first(...)` or `last(...)`
(PIE-S2334, `set schema_version = 2 to check it`). `any_value`, `nth`, `head`,
`arg_max`, `argmax`, `max_by`, `idxmax`, `arg_min`, `argmin`, `min_by` and
`idxmin` calls are PIE-S2103 with a hint to the `first` form, and a `def first` or
`def last` is PIE-S2398 with a rename suggestion. Semantic Metadata Artifact v1
lists neither aggregate, as it lists no `string_agg`. An internal order
key may be the name of a `let` that names a field, in a single file and in a
project, as for `string_agg`; one that fails the order proof (a computed `let` key
included) is that PIE-S2104 alone in both. A computed `let` as the key of a
`string_agg` is for single files: a project refuses it with PIE-S2333, and beside a
JOIN `compile_query` does with PIE-R1004. A `let` name as the value is accepted in
both, and a computed `let` value is the PIE-S2315 alone in both.

The PostgreSQL SQL of the `shop_plants` query of the [style guide](style.md):

```sql
SELECT
    "shop_id" AS "shop_id",
    (ARRAY_AGG("plant" ORDER BY "sold_at" ASC, "id" ASC))[1] AS "first_plant",
    (ARRAY_AGG("plant" ORDER BY "sold_at" DESC, "id" DESC))[1] AS "latest_plant",
    (ARRAY_AGG("plant" ORDER BY "price_cents" DESC, "id" ASC))[1] AS "priciest_plant",
    (ARRAY_AGG("plant" ORDER BY "price_cents" ASC, "id" ASC))[1] AS "cheapest_plant",
    (ARRAY_AGG("pot_size" ORDER BY "weight_kg" ASC, "id" ASC))[1] AS "lightest_pot"
FROM "nursery"."sales"
WHERE "weight_kg" IS NOT NULL
GROUP BY
    "shop_id";
```

**MySQL project `first` and `last`.** A MySQL project writes
`first(x, order by k, id)` as `MAX(CASE WHEN t.r1 = 1 THEN t.x END)` over the
derived table `(SELECT t.g, t.x, ROW_NUMBER() OVER (PARTITION BY t.g ORDER BY
t.k ASC, t.id ASC) AS r1 FROM ... AS t) AS t`, with one `ROW_NUMBER` per
`first` or `last` and `last` with every direction flipped, only in the forms
below. They follow the statements of the Phase77 raw qualification of MySQL
8.4.12, which ranked every value of a statement by one key list, both ways,
and its emission experiment matched them on PostgreSQL and MySQL.

- The query reads one source by its own name, not through a relation alias
  such as `let base = rows` and `from base`, directly or through a WHERE that
  is an `and` of `f is not None` tests and at most one `f == p` test. Each
  `f is not None` tests a nullable order key of a `first` or `last`, each key
  once.
  The `f == p` test compares the GROUP BY key, or without GROUP BY a non-null
  `Int` (BIGINT) field, with a non-null `Int` header parameter, the query's
  only one; a query with a header parameter has this test.
- It groups by one non-null `Int` (BIGINT) field, selects it first and orders
  by it ascending, or it has no GROUP BY and no ORDER BY.
- Every other select item is a bare `first` or `last`, each ordered by the
  same key list, field for field and direction for direction, and the query
  has no other aggregate, row `let`, JOIN, DISTINCT, LIMIT, window or set
  operation and reads no other relation or upstream query.
- Each value is a nullable `Int` (BIGINT), `Float` (DOUBLE), `Text`
  (VARCHAR(32) or VARCHAR(64) in `utf8mb4_0900_bin`, the two lengths the
  qualification used) or `Decimal` (DECIMAL(65,30)) field, and each order key
  an `Int` (BIGINT) field or a nullable `Text` field of that VARCHAR that the
  WHERE proves never None.

The rank column is `r<ordinal>`, lengthened with `_` past every name the
derived table carries that is not ASCII, then while it equals an ASCII one
without case, as MySQL compares column names. The result keeps the value's
carrier and is nullable. Emission and its verifier derive the forms from the
plan, compiled replay from the compiled records and the pure observation
boundary from the observation document. A relation alias leaves no trace in
the records or the document: its SQL is byte for byte the direct read's, and
its records and document differ from the direct read's only in the source
text's positions and digest, so only emission and its verifier refuse it.
The document holds no header parameter, since portable export of a query with
one is `OUTSIDE_SCHEMA`, so the pure boundary judges only the forms without
one. A `Bool`, `Date`, `Timestamp` or `UUID` value, whose column metadata
MySQL changed, and every other form keep PIE-B1003
`first_last_not_admitted`, retained exceptions (D77.07), and so does
a query in these forms that emission refuses for another reason: beside that
refusal, such as an output label longer than 256 characters, or alone for the
contract's SQL or artifact byte limit, which such a query never reaches.

**Conditional count and sum, and the test of a group.** A generator `BODY for o in SOURCE if TEST` is
written only as the only argument of a call, with one `for` and at most one
`if`; a conditional in TEST takes parentheses, as in Python. Its meaning is
fixed by SOURCE alone: a relation name (a source, table, query, import or
`let` of the query) is every row of that relation, as in `any(...)`; `group`,
when no such relation is named `group`, is the rows of the current group: the
rows that `from` and `where` keep with this key, each as often as it occurs,
the rows `count()` counts. A relation or `let` named `group` keeps its meaning
in `from` and `any(...)`.

A single file and a `schema_version = 2` project admit four generators:

- `sum(1 for o in group if TEST)`: the number of rows of the group whose
  TEST is True (a None TEST is no match). An `Int`, never None, 0 for none.
- `sum(o.f for o in group if TEST)`, `f` an `Int` field or an alias of `Int`:
  the sum of the non-None `o.f` of the rows whose TEST is True. An `Int`, never
  None, 0 when no row matches; a sum outside signed 64 bits is an error.
- `any(TEST for o in group)`: True when TEST is True for at least one row of
  the group. `all(TEST for o in group)`: True when TEST is True for every row
  of the group. Each is a `Bool`, never None; with no row (a query with
  aggregates and no GROUP BY over an empty input) `any` is False and `all` is
  True, as in Python. The body is the test: neither takes `if` (count the
  exceptions instead, `n = sum(1 for o in group if q and not p)`, then
  `having n == 0`).

Each is a whole aliased SELECT item of a grouped query, or of a query with
aggregates and no GROUP BY (whose whole input is one group), as every other
non-window aggregate; `having` and `order by` read its output name. TEST is a
Bool row expression that reads the member's fields as `o.f` and, besides
them, only GROUP BY key fields; it holds no aggregate, window, `any(...)`,
generator, relation read or captured field. A relation with JOIN inputs takes
no group generator yet: join in one query and group it in another that reads
it with `from`.

The test of a group reads TEST in two steps. Each row's TEST is evaluated as
WHERE evaluates the same expression, so it is True, False or None; then
`any` is True when some row's TEST is True and `all` when every row's TEST
is True, a None TEST being "not True" (Python's `any([None])` and
`all([None])` are False too). The fold agrees with Python always; a row's
TEST agrees with Python's truthiness of the same expression except where a
None reaches `not`, `!=` or `not in`, or `==` compares two Nones: Python
makes those True (`not None`, `None != "x"`), SQL keeps None. So over
`flagged = [None]`, `all(not o.flagged for o in group)` is False in Pietto
and True in Python, and over `status = [None]`, `any(o.status != "x" for o
in group)` is False in Pietto and True in Python. Write Python's meaning
where you want it: `all(not coalesce(o.flagged, False) for o in group)`,
`any(o.status != "x" or o.status is None for o in group)`. A `not in` over a
nullable field warns (PIE-S2384) in TEST as in WHERE. pandas
`GroupBy.all()`/`any()` skip None (`skipna=True`), so pandas `all` of
`[True, None]` and of `[None]` is True where Python and Pietto give False.

In a SELECT item `any(... for o in group)` is always the test of a group:
while a relation or `let` named `group` is visible there it is refused
(PIE-S2334 ``Generator over group in any: group is the relation group, not
this group; rename the relation group to read this group's rows``), as
`sum` and `all` are; in a WHERE, a row `let` and a JOIN `on` it keeps its
relation meaning (with no relation named `group` there it is PIE-S2301,
``a group's rows exist only after `group by`; test a row's own fields
directly``). `any(...)` and `all(...)` of a group in `having` are refused
(PIE-S2334 and PIE-S2308): select the test and read its output name there.
A `def any` or `def all` is PIE-S2398. The other refusals are listed in the
PIE-S2334 row of
[diagnostics](spec/diagnostics.md). A `schema_version = 1` project refuses
every generator at check with PIE-S2334 (``sum(... for ...): a
schema_version = 1 project has no generator in the current syntax; set
schema_version = 2 to check it``). In a project TEST also reads query header
parameters (`if o.id > cutoff`). It reads
no `let` of the query, a computed GROUP BY key included (PIE-S2334
``Generator reads the let k outside its member; write the let's expression
over fields of o, such as `o.f` ``): write the let's expression with member
fields, such as `if o.id + 1 > 2`. A project `any(... for o in group)` outside
a SELECT item that names no relation keeps its own PIE-S2301 `Unknown
relation: group` at the `any(...)` (PIE-S2334 `ANY is not supported in this
context` in `having`) and suggests what a single file suggests.

PostgreSQL emits the count as `COUNT(CASE WHEN TEST THEN 1 END)` and the sum
as `COALESCE(CAST(SUM(CASE WHEN TEST THEN CAST(f AS pg_catalog.int8) END) AS
pg_catalog.int8), 0)`; TEST is written as the same expression in a WHERE
would be. MySQL writes the count the same way, `COUNT(CASE WHEN TEST THEN 1
END)`, a `BIGINT`, and refuses the sum with PIE-B1000 `MySQL conditional sum
of an Int argument is not supported`, as MySQL adds integers in DECIMAL.
The test of a group is `(COUNT(CASE WHEN TEST THEN 1 END) > 0)` for `any`
and `(COUNT(CASE WHEN TEST THEN NULL ELSE 1 END) = 0)` for `all`: COUNT is
never NULL, so no row gives False and True, and a None TEST takes no `WHEN`
branch, so it counts for `all` as a failure. Single-file MySQL writes the
same form, an integer 0/1 (the computed-Bool wire type), as a two-database
differential checked.

Project SQL (`emit-sql --project`) writes the same forms on PostgreSQL
(`COUNT(CASE WHEN TEST THEN 1 END)` and the `COALESCE`d checked `SUM`), each
result a non-null `pg_int8`, the sum's R13 requirement with the evidence
`target_checked_signed64_narrowing`; compiled bundles and live templates
carry them unchanged. A test that reads no field (`if True`) checks, but
project SQL refuses it (PIE-B1003 `conditional_test_field_missing`). MySQL
project SQL emits the conditional count and tests of a group when the
predicate reads a field and has a proven `Bool` representation. A group
test that reads no field (`any(True for o in group)`) is PIE-B1003
`group_test_field_missing` on both targets. Tests return a non-null
Boolean on both targets. A MySQL conditional sum still needs the checked
sum forms above or is PIE-B1004 `sum_range_proof_missing`.

`count(x)` of a `Bool` field counts every row whose `x` is not None, False
included; outside a window call a single-file check warns about it
(PIE-S2388) and names `sum(1 for o in group if o.x)`, which counts the rows
where it is True.

Over a source without a shape, whose fields have no type, GROUP BY keys and
aggregate arguments read its fields by name, and an aggregate is checked as
over a row of field types its argument allows, with one type for each field
however often the argument reads it: `count(x)`, `count(x + 1)`,
`count(x * x - x)`, `count_distinct(lower(t))`, `sum(x * 2)` and `min(x)`
pass. A part of the argument whose type is known, such as a literal or a
built-in call, is still checked as over a known row: `count(x + "a")`,
`count(x % 2.5)`, `count(lower(x + 1))` and `count(len(x) + x)`, which no type
of `x` makes typed, are PIE-S2315 at the call, as is a form that requires a
known input, such as `min(x + 1)`. A `None` operand has no type and is not
checked, as the database types it from the other operand: `count(x + None)`
passes; with a known numeric `x`, `count(x + None)` still reports PIE-S2315
for the unsupported argument form.
An argument with an error of its own, such as `count(x and 1)` (PIE-S2105),
reports nothing more. The ORDER BY of a grouped relation over such a source
is PIE-S2321 at the clause, whatever its keys. These checks do not make
aggregation over an unknown input row available to SQL emission: even
`n = count()` keeps an unknown output type, and `emit-sql` refuses it with
PIE-B1000, or with PIE-I1000 for a grouped window. A relation that reads one
over such a source also reads its outputs as of unknown type.

A single-file aggregate over JOIN rows must not read rows that a JOIN may
repeat. `count()` without an argument counts joined rows and needs no proof.
`min`, `max` and `count_distinct` need none either: each depends only on the
set of non-None values a group holds, and a JOIN that repeats a row only
repeats a value already in that set. `first` and `last` are not checked
here: over any JOIN rows they are PIE-S2334 (above). Every other aggregate
must pass the following conservative rule; a failure is PIE-S2381 at the
aggregate call in every check mode. An aggregate that a scalar composition
wraps, such as the `sum` of `coalesce(sum(x), 0)`, `sum(x) % 3` or
`sum(x) * 100 / count()`, reads the same JOIN rows and passes or fails the
rule as it would alone.

Start with the inputs the aggregated value reads, following `let` values.
An internal `order by` key or the delimiter of `string_agg` contributes no
inputs. Also include each source input whose declared unique key
(`name = unique(...)` in its shape) is
entirely in GROUP BY with every key field never None in the source shape.
Field-renaming `let` keys count; computed keys do not. Close that set using
only required equalities, the `==` comparisons of two fields of different rows
among top-level `and` operands, that match every field of a unique key of an
input to fields of inputs already in the set; the key fields may be nullable.
A unique key is one that the input's source shape declares, or, for a grouped
table or query that selects each of its GROUP BY keys as its plain read
(`order_id` or `oid = order_id`), every output that selects one: GROUP BY
gives one row per distinct key tuple, and a NULL key, one group, never equals
anything under `==`. A key selected under two names (`order_id` and
`oid = order_id`) is matched only by an `on` that matches both; a project
reads both names as one value of the key (see below).

- In an INNER or LEFT JOIN's `on`, an equality written by hand, such as
  `orders.customer_id == customer.id`, or one in the body of a relationship
  call there, adds the JOIN's own input in this way; both spellings prove the
  same. In an INNER JOIN's `on` it may also add an earlier input, such as the
  FROM input when the equality matches its key to the JOIN's input.
- A RIGHT JOIN's `on` also adds an earlier input whose key it matches: a row
  that this JOIN keeps without a match has only None there. So
  `from customers right join orders on orders.customer_id == customers.id`
  grouped by `customers.region` admits `sum(orders.amount)`.
- A LEFT JOIN's `on` adds an earlier input whose key it matches, and the `on`
  of a RIGHT or FULL JOIN adds that JOIN's own input, only for an aggregate
  that reads none of the rows the JOIN keeps there without a match, where the
  match does not hold: the LEFT JOIN's rows without its own input, and the
  RIGHT or FULL JOIN's rows without an earlier one. Pietto decides this from
  values, by the one proof that single files and projects share (below): the
  argument, a field or an expression, is None in those rows, WHERE is never
  true there, or a later JOIN drops them. So
  `from customers left join orders on orders.customer_id == customers.id`
  grouped by `customers.region` admits `sum(orders.amount)`,
  `sum(-orders.amount)`, `count(orders.id)` and `avg(orders.amount)`, and the
  spellings `from orders right join customers on ...` and
  `from orders full join customers on ...` admit them too; adding
  `left join items on items.order_id == orders.id` to the first also admits
  `sum(items.qty)`. An argument that is not None there, as
  `count(coalesce(orders.amount, 0))` or `count(customers.id)`, is
  refused.
- In the WHERE, only the equalities of a relationship call that is a
  top-level `and` operand may add an input, any input; a hand-written WHERE
  equality adds none. A top-level `and` operand `x.f is None`, where `x` is a
  LEFT JOIN's input and its source shape declares `f` never None, adds `x`:
  WHERE then keeps only the one row `x` NULL-extends for each row without a
  match (`where orders.id is None` after `left join orders`). Under `or` or
  `not`, or for a field that may be None (`orders.note`), it adds nothing,
  and `is not None` adds nothing either.

The set must then contain the FROM input and every JOIN input; the relation of
an `any` or `not any` filter is never one. A CROSS JOIN adds no dependency,
and neither does an equality or a call under `or` or `not`. Keys are taken
from source shapes and from the GROUP BY keys of a grouped table or query,
never inferred through other tables or queries. A FULL JOIN whose `on` matches
the key of an earlier input adds that input only in rows that a later INNER or
RIGHT JOIN matched by a key of the FULL JOIN's own input, as described for
projects below. Group protection uses the source's never-None key so a
NULL-extended part remains one fixed value within a group.

PIE-S2381 names the JOINs that may repeat the aggregate's rows, as a
project's PIE-S2333 does, and the remedies that can close the rule: matching a
declared unique key of each named input in `on` with a relationship call or a
mandatory positive equality written by hand, `any(...)` for an input that only
filters rows, or aggregating in a separate query first. Every PIE-S2381 message
then names the two-level route below, whatever its remedies; a project's
PIE-S2333 cause does not name it, but the same route closes it. Where the `on` of a
LEFT JOIN already matches the key of an earlier input, or that of a RIGHT
or FULL JOIN the key of its own input, the missing piece is not the key: the
aggregate reads the rows that JOIN keeps without a match, and the remedy says
``read no row that JOIN orders keeps without a match`` instead. Where the
aggregate already reads none of those rows, another JOIN repeats its rows, and
a single file does not name that input. An input whose key only the `on` of
FULL JOINs after it matches is not named either; the refusal then names
only the last two remedies. A single file does not name the LEFT JOIN of a
source that WHERE keeps NULL-extended on every row (`where payments.id is
None`) as repeating; a project can still name it where its `on` reads no
earlier input, or where an aggregate or a GROUP BY key reads its None or a later
input whose `on` matches its unique key, directly or through other inputs, as
`left join refunds on refunds.id == payments.id` does. In both modes
its `on` does not count as matching a key: with
`left join orders ... left join payments on payments.order_id == orders.id`
and that WHERE, the refusal asks for a unique key of orders, not for rows
that JOIN payments keeps without a match, which are the only rows WHERE
keeps. The matching key may
be nullable; this does not relax the separate GROUP BY requirement that a
source key used to start the grouped set have fields that are never None. It
never suggests grouping by such a
key, which would change the result's grain. With
`inner join customer on orders.customer_id == customer.id`, where the shape of
`customer` declares no unique key, `count(orders.id)` grouped by
`customer.name` reports:

```text
An aggregate may read rows repeated by JOIN customer; match a unique key of customer in `on`, use `any(...)` for an input that only filters rows, or aggregate in a separate query first; two-level route: group a first query by a unique key of each input the aggregate reads and by every other field that query selects, select an aggregate such as `count()` in it too, then aggregate in a second query that reads `from` it
```

Once the shape declares `customer_key = unique(id)`, the same `on` proves that
each order matches at most one customer, as the relationship call
`OrderCustomer(orders, customer)` does.

**The two-level route.** To aggregate values that a JOIN repeats, use two
queries. The first groups by a unique key of each input the aggregate
reads and by the other fields it selects for the second query (PIE-S2318
otherwise), so it has one row per row of those inputs (a LEFT JOIN that
matches none of them adds one row of None per other group key, which an
aggregate of their fields skips); the second reads `from` the first and
aggregates its rows, each once. A JOIN of orders to their items and to their payments
repeats each item once per payment of its order, so `avg(item.qty)` over
it is refused, also when the query groups by `orders.id`. There each item
of a group repeats equally often and the average would not change, but the
rule has no proof that a group key fixes how often each row repeats; the
same query grouped by `orders.customer_id` weights orders by their payment
counts. In two levels:

```pietto
shape Order:
    id: Int
    customer_id: Int
    order_key = unique(id)

shape Item:
    id: Int
    order_id: Int
    qty: Int | None
    item_key = unique(id)

shape Payment:
    id: Int
    order_id: Int

source orders: Order = postgres.table("orders")

source items: Item = postgres.table("items")

source payments: Payment = postgres.table("payments")

query per_item:
    from orders
    let item = items
    left join item on item.order_id == orders.id
    let payment = payments
    left join payment on payment.order_id == orders.id
    group by item.id, item.qty, orders.customer_id
    select:
        item_id = item.id
        qty = item.qty
        customer_id = orders.customer_id
        joined_rows = count()

query average_qty:
    from per_item
    group by customer_id
    select customer_id, average_qty = avg(qty)
```

`per_item` has one row per item (and one per customer for the orders
without items, whose `qty` is None and is skipped by `avg`). A grouped query
selects at least one aggregate (PIE-S2320), here `count()`, which needs no
proof. The usual case counts per order and sums per customer: the first
query groups by `orders.id` and the order fields it keeps and selects
`lines = count(item.id)`, and the second selects `sum(amount)` and
`sum(lines)` (see the [style page](style.md)); without a declared key of
orders that count is PIE-S2381 itself. The route is two ordinary grouped
relations: single files emit it on PostgreSQL and MySQL; an
EXPLICIT_MODULES project emits, compiles and binds it on PostgreSQL, while
its MySQL emission blocks each Int `sum` (PIE-B1004
`sum_range_proof_missing`), as for any project MySQL Int
`sum` outside its cell, except the S03 forms T1 and T2 and their MC s03n
neighbours stated above. The style page's example, whose `amount` is non-null,
is not T1; since `0.2.2` (MC G8) MySQL emits it, and levels above it, as the
chains of levels stated above.

A known limitation: no proof uses a group key that fixes part of a declared
composite key. With `line_key = unique(order_id, product_id)` on
`lines`, a query over `lines` with
`inner join prod on prod.id == lines.product_id`, grouped by
`lines.order_id`, reads each product at most once in a group, yet
`string_agg(prod.name, ", ", order by prod.name)` or `count(prod.name)`
there is refused, with PIE-S2381 in a single file and PIE-S2333 in a
project; use the two-level route above.

GROUP BY accepts fields and `let` names that rename fields. The grouping
extensions ROLLUP, CUBE and GROUPING SETS are not available:
`group by rollup(a)` and `group by cube(a)` are PIE-P1000 at the `(`, whose
message says that `group by` lists names, and `group by grouping sets ((a))`
is PIE-P1000 at `sets`. Self-join keys
such as `customers.id` and `peer.id` remain distinct; a bare and qualified
read of the same field remain one key. SELECT aggregates must be directly
aliased (PIE-S2313). `having` and grouped ORDER BY read their selected
outputs. ORDER BY after an ungrouped aggregate is PIE-S2334 even when fan-out
is safe. This rule does not widen the existing aggregate argument/type domain
or any window contract beyond the admitted window families.

The proofs that follow hold in a single file too, but where the text names a
project alone. In an explicit-module project, an aggregate over one input must
not silently count that input several times because another JOIN side can match
repeatedly.
Every boundary that can multiply its rows needs the existing exact fan-out proof.
An all-non-null unique group key of the other side can supply a group proof;
a mandatory positive equality to a matching declared unique key can supply a
bounded-match proof where the current JOIN kind and NULL state permit it.
In both single files and projects a mandatory positive equality is a top-level
`and` conjunct of `on` that compares two fields, bare or qualified, with `==`;
one written by hand, as in
`inner join customers on orders.customer_id == customers.id`, proves what the
same equality in a relationship body proves. It matches a key, also the key
of an earlier input that a LEFT JOIN's `on` matches, only where the
comparison keeps the key side's distinctions: its two fields have the same
type (a `Decimal` of any precision and scale, an alias as the type it names),
one is an `Int` and the other a `Decimal`, which every target compares
exactly, or one is a `Date` and the other a `Timestamp`, where a date
compares as its midnight. A `Float` compared with an `Int` or a `Decimal`,
either way round, matches no key: PostgreSQL and MySQL compare it in
binary64, where the `Float` 2**53 equals both `Int` keys 2**53 and 2**53 + 1.
An `Any` field matches no key either, whatever the other field's type,
another `Any` included, since either may hold such a `Float`. An
aggregate over the other side then gets the refusal of an unmatched key,
PIE-S2381 in a single file and PIE-S2333 in a project (PL.134). A project
also matches the keys that `check` derives for the query a JOIN reads,
whatever that query does: a key it carries from its FROM input, the GROUP
BY keys of a grouped query, and the keys of a query with an `any(...)`
filter, a `let`, a window,
QUALIFY, `select distinct`, a JOIN, a set operation or a FROM over a query
block. A project reads which GROUP BY key an output selects
from the GROUP BY items, never from the order of the select list, and a
key's outputs in any order: the field, `x = id`, a `let` that renames the
field and the `let` of a computed key each select their key, and an `on`
that matches either of two outputs that select one key matches it. The
outputs that select GROUP BY keys holding a key of the grouped query's own
input, such as `id` of `group by id, grp` over a source keyed by `id`, are
a key too; a nullable unique key keys the groups whose key is not NULL, as
on a source. A query that reads a grouped query keeps these keys, a `let`
there that renames such an output included. A `select distinct` query's
whole row is a key of its rows. An INTERSECT or EXCEPT ALL whose left input
has no strict key is its own row domain, as a source's rows are. These keys
and row domains enter every fan-out proof that reads an input's keys.
A relation with a `limit` of 0 or 1 keeps at most one row, and an EXCEPT
of a query by itself keeps none: no column is a key of theirs, the key of at
most one row, beside the keys they keep, and an `on` equality that reads
such a relation matches it. A capturing let's `limit` keeps at most one row
for each outer row only, which is no such key, and a JOIN that NULL-extends
such a relation keeps only its other keys, for the rows it NULL-extends
repeat. The two reads of the query that such an EXCEPT reads twice
are one CTE, which PostgreSQL computes once and MySQL computes once or
merges into each read. A merged read runs again each capturing let's
`limit` that the query reads, itself or through the relations and blocks
it reads, and such a `limit` may pick other tied rows each time: an EXCEPT
of a query that reads one keeps its other keys only, and of any other
query both reads give the same rows.
A grouped query without a JOIN leaves out of its key a GROUP BY key that
it fixes: a top-level `and` conjunct of WHERE or HAVING that is
`x == c` of an `Int` key `x` and an `Int` literal, `-1` included, or of a
`Text` key and a `Text` literal, which every target compares by its bytes
(`COLLATE "C"`, `utf8mb4_0900_bin`, `COLLATE BINARY`, and on the DuckDB
route its empty default collation, which the session reads back), so the
rows it keeps hold one string, or `x is None`, fixes `x`, and so does one
of WHERE alone that is `Float(x) == c` of an `Int` key and an `Int` or
`Float` literal below 2**53 in magnitude, which one `Int` at most casts
to, or any of these `==` written `not (x != c)`, which keeps the same rows
(HAVING refuses the last two with PIE-S2327); under bind-safe such a
`Float` conjunct fixes `x` only where its bound value is below 2**53 in
magnitude (see [Execution](execution.md#values)); `x == y` of two `Int` keys makes them one value,
whose outputs are one value class; a WHERE name reads the key that it, or a
`let` alias of it, names. No `==` fixes a `Float` key, as `0.0 == -0.0`
(`x is None` still does).
A query without a JOIN, grouped or not, reads its own WHERE the same way:
a field of its input that such a conjunct fixes leaves each key of the
input that holds it, which keeps the rest as its key, as in `from p where
grp == 1` over a query `p` keyed by `key` and `grp`; a unique key that may
hold NULL, whose NULL rows may repeat, leaves out only a field fixed to a
value, not one `x is None` fixes, and a WHERE that leaves every field out
of a key keeps at most one row. A
computed key that no such conjunct makes equal
to another, that is none of the forms below, and whose value reads only
literals and `Int` fields of the query's input that are GROUP BY keys
themselves, as `let g = key % 3` or `coalesce(key, 0)` with
`group by key, g`, is fixed by those keys and leaves the key too; one that
reads a header parameter stays in the key. A key is determined by another, and
determines it, where it is that key's own field or one of the closed `Int`
forms `x + c`, `c + x`,
`x - c`, `c - x`, `x * c`, `c * x` (`c` an `Int` literal, a negative one
included, not 0 for `*`) and `-x` of that field, nested and through `let`
names; such a form of a
field that holds a key of the grouped query's input keys the groups as the
field does. While the choices number at most 16, the groups are keyed by
each choice of one output of every set of keys that determine each other,
and by each choice of one image of every field of such an input key; with
more, only by the choice that takes the first GROUP BY key each time, and
an input key also by the GROUP BY keys that name its fields themselves.
Where WHERE or HAVING fixes every GROUP BY key, the query keeps at most one
group, keyed by no column and still by all its GROUP BY keys where its
outputs select them all, a key that a JOIN that NULL-extends it keeps. A
grouping keeps all these choices while those of its groups and of its
input's keys number at most 64 in all, and a JOIN pairs each key of one
input with each key of the other while the pairs number at most 64; past
that each keeps only the keys that a query has without these choices, by
all its GROUP BY keys or by the GROUP BY keys that name the fields of an
input key, and the keys derived from them, so that the choices never
multiply over nested groupings or a chain of JOINs. On
`Int` each form is one to one, NULL only for NULL: an
overflow fails the statement on PostgreSQL and MySQL, and SQLite writes no
such arithmetic without a range proof. A project takes nothing else from
WHERE and HAVING.
Where a FULL JOIN's `on` already matches the
key of an earlier input,
which proves nothing by itself, a refusal names only the last two remedies; where it
matches the key of its own input, it names the rows that JOIN keeps without a
match, as for RIGHT. A single file matches the keys
a source's shape declares and the GROUP BY keys of a grouped table or query. A project takes these
equalities only from `on`, never from WHERE, not even from a relationship call
there; a single file also takes those of a relationship call in WHERE (see
above), never a hand-written WHERE equality.
A filtered relationship may preserve an upper bound but does not prove coverage.
OR, a NOT other than WHERE's `not (x != c)` above, a source name, a
same-shaped row or a key on the aggregated side alone does not supply the
missing proof. Nullable keys retain their existing
NULL-sensitive restrictions, especially after RIGHT/FULL unmatched rows.
A project refuses such an aggregate with PIE-S2333 at the relation, naming
the JOINs that PIE-S2381 names. Neither a single file nor a project repairs
a fan-out itself, as by aggregating an input before the JOIN: where a remedy
applies, the message names it, such as
`aggregate in a separate query first`. A JOIN relation that also mixes an aggregate
with another projection without GROUP BY (PIE-S2312) reports PIE-S2381 at
each refused aggregate after that PIE-S2312 instead, in a project as in a
single file, also beside a refused `let:` clause or WHERE (see PIE-S2312
in the [diagnostics](spec/diagnostics.md)). Neither a single file nor a
project reports that PIE-S2381 when a SELECT item, a window, QUALIFY, an
ORDER BY key, or a refused WHERE or `let` value reads a name that several
inputs have (PIE-S2335) or a dotted name of no field (PIE-S2102).

The bounded RIGHT/FULL proof starts only when each left row has at most one
RHS match. A RIGHT or FULL JOIN can then keep unmatched right rows beside an
all-`None` left extension. An aggregate keeps its proof when it reads none of
those unmatched rows: its argument is `None` there, WHERE is never true there,
or a later JOIN's `on` never matches them. Pietto decides this from values. A
field of the all-`None` side is `None`; a field that its input declares never
`None` and that no LEFT, RIGHT or FULL JOIN may null-extend is not;
comparisons of `Int` or `Bool` constants, `in ()` (false), `not in ()` (true),
`coalesce`, `nullif(x, x)` and a conditional whose condition is decided there
give constants; and an `and` of comparisons of one field with `Int` constants
that no value satisfies together, such as `c.id > 5 and c.id < 3`, is never
true. The proof also holds when WHERE holds every field of a unique key of
the right input to one `Int` constant, with `==`, `in` and one value, or
`>=` and `<=` of the same value, joined by `and`: then the aggregate reads
those rows of one right row at most. So after
`right join c on order_customer(orders, c)` and `cross join r`, `count(r.id)`
grouped by `orders.id` is accepted with `where r.id is None`,
`where orders.rush or c.id is None`,
`where (orders.amount if orders.rush else 0) > 0` or `where c.id == 3`,
while `where c.id is not None`, `where c.id > 2 and c.id < 5`,
`where c.id in (3, 4)` and `where c.region_id == 3` read the unmatched rows
of two customers, which the CROSS JOIN repeats, and are PIE-S2333. Other
correlations, such as `c.id > 3 and c.id < 5`, which admits one `Int`, are
not used.

A LEFT JOIN is the mirror: its `on` matching a key of an earlier input bounds
each right row to one row of it, except on the row it keeps for a left row
without a match, beside a NULL-extended right input that several such rows
share. An aggregate keeps that proof when it reads none of those rows, decided
from values as above (its argument is None there, WHERE is never true there,
or a later JOIN drops them). One that reads only such rows, because WHERE is
never true where the right input's never-None fields are not None (as in
`where orders.id is None`), reads one row per left row, so its left side
determines the right input.

A FULL JOIN keeps the rows without a match of both sides, so its `on` matching
a key of an earlier input proves nothing by itself: several of its own rows may
stand beside one all-`None` left part. Where the `on` of a later INNER or
RIGHT JOIN matches a key of the FULL JOIN's own input, that input is not
`None` in the rows it matched, so there the match holds. After
`from customers full join orders on orders.customer_id == customers.id` and
`inner join items on items.order_id == orders.id`, `sum(items.qty)` grouped by
`customers.region` is accepted; the JOINs between the two must each give a
left row at most one row.

One `on` may tie its JOIN's input to two earlier inputs, a JOIN triangle. In a
row that an INNER or RIGHT JOIN matched, each key match holds by itself, so
after `from items`, `cross join customers` and
`inner join orders on items.order_id == orders.id and orders.customer_id == customers.id`
an item has one order, and that order one customer: `sum(items.qty)` is
accepted, while `sum(orders.amount)`, which the items repeat, is refused. A
LEFT JOIN with this `on` keeps an item without such an order beside every
customer, so `sum(items.qty)` over it is refused.

`count()` counts joined rows and needs no input-row fan-out proof, and neither
do `min`, `max` and `count_distinct`, which depend only on the set of values
a group holds. Unsupported cases remain
PIE-S2333, whose message may identify repeating JOINs and available unique-key
or group-key remedies. A comparison or a relationship-predicate call under
`count`, such as `count(x > 0)` or `count(Rel(a, b))`, is PIE-S2315 at
`check`, while `count` of a `Bool` field and of `and` or `or` of fields
emits. ANY does not widen that domain. Project and single-file PostgreSQL
`sum(Int)` follow the checked `bigint` rule described above; project MySQL
emits it only in the [MySQL project sum(Int) forms](#mysql-project-sumint-forms)
and is PIE-B1004 `sum_range_proof_missing` elsewhere.

```pietto
shape Customer:
    id: Int
    name: Text
    customer_key = unique(id)

shape Order:
    id: Int
    customer_id: Int
    amount: Int

source customers: Customer = postgres.table("customers")

source orders: Order = postgres.table("orders")

relationship OrderCustomer(order: Order, customer: Customer):
    order.customer_id == customer.id

query orders_per_customer:
    from orders
    let customer = customers
    inner join customer on OrderCustomer(orders, customer)
    group by customer.name
    select:
        customer_name = customer.name
        order_count = count(orders.id)
        largest = max(orders.amount)
```

The declared customer key is the relevant match premise; the relationship's
name alone is not. Removing that premise can make aggregates over order fields
unavailable even though the JOIN itself is legal. Selecting a SQL target still
requires the target's representation and aggregate proofs.

Grouped relations preserve group-key order and selected aggregate output
identity. `having` and grouped result ordering use the current selected
output rules; they are not general post-aggregate expression languages.

In EXPLICIT_MODULES projects, a group key may also name one row `let` binding
whose value is computed, such as `bucket = amount * 2` with `group by bucket`;
the key is selected by that `let` name. Emitted SQL establishes the value once
in its LET stage and groups by that qualified column, never by a repeated
expression, an ordinal, or an output alias. Such a key is not assumed injective
and never supplies source-row grain. It passes the same comparison-domain check
as a field key: Int keys use the LET site's proven range, Decimal keys keep the
value's exact precision and scale, Bool and Text keys keep their comparison
domains, and Float keys compare by Float equality, so a key may show a zero
sign some of its members do not have. Project emission emits a computed Float
key where it emits the computation ([Float values](#float-values)). Grouped result ordering may name the
key's selected output; without JOIN inputs a `having` reference to that
output keeps its existing rejection. With JOIN inputs the key records every JOIN
side its value reads, including both sides of `agg.rid > r.rid`, but it never
proves that a side is unique per group, so it never removes a fan-out refusal;
only direct field keys that form a strict unique key, as described above, can
do that. There, `having` and grouped result ordering may name the key's
selected output. In a single file, QUALIFY uses its complete selected-output
and pre-window-input namespace. In an EXPLICIT_MODULES project, QUALIFY keeps
the project query-block rule: its selected bindings are window results, not
ordinary projection aliases. In either mode, a window argument, PARTITION BY
or ORDER BY that names the computed key keeps its existing window-specific
refusal (see [Windows](#windows)).
In a single file with a known input row, a GROUP BY key may directly name
one concrete computed row `let`, and SELECT may read that same binding,
with or without an output alias. It keeps the binding's inferred type and
nullability. The computation may read earlier lets; an alias whose entire
value names another computed binding is still refused. Two bindings keep
their separate identities even if their expressions are equal, while
repeating one binding as a key is PIE-S2317. PostgreSQL and MySQL emit the
computation as a group-key value; a literal or signed literal must not become
a SELECT-position ordinal, so GROUP BY and ORDER BY write a key `2` as
`COALESCE(2, 2)`. MySQL knows a computed key only as a whole output or ORDER BY
item, and one with `any(...)` not even there. Elsewhere single-file MySQL
writes `MIN(key)`, and for a `Text` `MIN(ANY_VALUE(key))`, which is the key, as
every row of a group has the same one; a key that reads only other keys needs
none, but some `having`s write it so too
([Relations of a file on MySQL](#relations-of-a-file-on-mysql)). This grants no
new source-row grain and does not change the window, HAVING or
aggregate-composition boundaries. The existing two-query route remains accepted.

A `let` binding that only renames a field, through other such bindings
or not, such as `k = qty`, or `g = r.n` with JOIN inputs, groups by that
field when GROUP BY names it, and in a single file and an EXPLICIT_MODULES
project alike SELECT may read the name when GROUP BY groups by that field,
written as the field or as such a name: `let k = qty` and `group by k`, or
`group by qty`, then `k` or `x = k`; a single file does so over an input
row of unknown type too. It selects that field's key, as selecting the
field does, and ORDER BY and HAVING may name that output; with JOIN inputs
an EXPLICIT_MODULES project accepts `x = k` then `order by x`, while
`check --project` refuses `k` then `order by k` with PIE-S2321 at the ORDER
BY item, which a single file accepts. A `let` alias of
a computed binding keeps its rejection. A single file still refuses a
qualified let name, a selected `let` name that is no GROUP BY key
(PIE-S2329 for `k`, PIE-S2102 for `x = k`, each with the hint `k is not a
GROUP BY key`, which PIE-S2329 leaves out over an input row of unknown type)
and a computed key over an unknown input row. A LEGACY_FLAT
check accepts these selections, and reports JOIN inputs with PIE-S2334. In
an EXPLICIT_MODULES project a selected `let` name that names no group key,
such an alias included, is PIE-S2333 at the table or query rather than an
unknown field.

### Float totals

A `sum` or `avg` of a `Float` has one form on each server, over the whole
relation, grouped, over JOIN rows without fan-out and over a window. A project
and a single file differ only in where PostgreSQL adds the zero:

| | `sum(x)` | `avg(x)` |
| --- | --- | --- |
| PostgreSQL, project | `SUM(x) + 0.0` | `(SUM(x) + 0.0) / COUNT(x)` |
| PostgreSQL, single file | `SUM(x + 0.0)` | `SUM(x + 0.0) / COUNT(x)` |
| MySQL | `CASE WHEN ABS(SUM(x)) < 1e300 THEN SUM(x) + 0e0 ELSE SUM(x * 0.5e0) * 2e0 END` | that `sum`, `/ COUNT(x)` |

Both are NULL where no row has a value.

- **A total outside binary64 fails the statement**, with SQLSTATE 22003 on
  PostgreSQL and error 1690 on MySQL. MySQL raises no error of its own: a `SUM`
  of two values of `1.7976931348623157e308` reaches the client as `0.0`, or as
  the largest DOUBLE where a window or a temporary table held it. The sum of the
  halves is in range whenever the sum is, and doubling it gives the sum or fails.
  MySQL also computes a grouped total that the query does not read, so a `Float`
  total past its range fails a statement there that PostgreSQL answers, and so does
  an `Int` total that a project emits.
- **A partial sum can fail too.** The server adds rows in an order that it
  chooses. Where values near 1e308 have both signs, PostgreSQL fails if a partial
  sum leaves binary64, also when the whole sum, or the mean, is within it. MySQL,
  which adds halves, fails later. So one database can fail where the other gives
  the value, and neither gives a wrong one. Divide such values before you sum them.
- **`avg` is the sum over the count.** PostgreSQL's own `AVG` also keeps a sum of
  squares and fails once that overflows, from about |x| > 1e154; this form does
  not. A mean that rounds to zero although the sum is not zero, which takes a sum
  below about 2.5e-324 for each row, fails on PostgreSQL and is `0.0` or `-0.0`
  on MySQL.
- **Rounding follows the order of the rows**, as in every binary64 sum, so the
  last digits of a total may differ between two runs or two databases. A total
  over a window with a unique order key adds each frame in that order.
- **`+ 0.0` and `+ 0e0`** give a sum of only `-0.0` the `0.0` that DuckDB and
  SQLite give. PostgreSQL keeps its sign, and so does MySQL for one value that
  it groups in a temporary table.
- **The column's own type.** A project's contract says that the column is
  binary64. A single file cannot see its type, and its totals fit each numeric
  one. PostgreSQL's `SUM` of a `real` column adds in `real`, where 40 million
  rows of `1.0` give 16777216; `x + 0.0` is a double precision value there, so
  the total and the mean are right. The total of a `numeric`, `DECIMAL` or
  `BIGINT` column is added exactly on both servers. MySQL then rounds it to a
  DOUBLE, and it adds within 65 digits, those after the point included: a grouped
  or window total past them becomes the largest number of 65 digits, without an
  error. Only `DECIMAL` values of more than 46 digits can reach that: a column that
  wide, or a computed value, such as a product of two narrower columns.

MySQL would compute every repeated `OVER (...)` again, so a window total there
reads its window by name from the `WINDOW` clause, where Pietto adds it as
`__pietto_window` in a single file.

## Windows

The following single-file window forms also apply to a relation with known JOIN
inputs. PostgreSQL and MySQL preserve resolved input bindings in their SQL.
Projects keep their separate completion and target limits.

Direct selected window expressions use a parenthesized `window` specification:

```pietto
shape User:
    id: Int

source users: User = postgres.table("users")

query ranked:
    from users
    select:
        position = row_number() window(order by id)
```

The bounded window identities are `row_number`, `rank`, `dense_rank`,
`percent_rank`, `cume_dist`, `ntile`, `lag`, `lead`, `first_value`,
`last_value`, and `nth_value`. `sum`, `count`, `avg`, `min`, and `max` may also
be used as direct aliased window projections when their ordinary aggregate
argument and result contract admits the call; a window does not count a field
typed by a shape (PIE-S2104), and over a source without a shape every
aggregate window that reads a field, as an argument or a partition or order
key, is PIE-S2103 (`window input schema must be concrete`), as every window is
outside GROUP BY, while `count() window()` reads none and is accepted;
under GROUP BY over such a source `check`
accepts a window, selected or in QUALIFY, as 0.1.4 did, and `emit-sql`
refuses the relation (PIE-I1000), since its groups type no field the window
reads. EXPLICIT_MODULES projects admit the same aggregate windows, selected,
over grouped rows, in a hidden QUALIFY window and over JOIN rows, with one
more rule: each argument is a direct field (an input field, under GROUP BY a
key or an aggregate output, or a `let` name bound to one). Another argument,
such as `sum(amount * 2)` or a `let` name whose value is computed, is
PIE-S2103 (`Unsupported window computation for function sum: argument must be
a direct field in a project`), once the ordinary aggregate argument rules
admit it (`count(1)` stays PIE-S2104). Project PostgreSQL SQL keeps the
project aggregate laws over the window: `sum` of an Int is
`CAST(SUM(CAST(x AS pg_catalog.int8)) OVER (...) AS pg_catalog.int8)`, which
fails with SQLSTATE 22003 rather than returning a wrong total, `avg` of an Int
is `AVG(CAST(x AS pg_catalog.float8)) OVER (...)`, `count()` is
`COUNT(*) OVER (...)`, and `min`, `max` and `count(x)` are the plain aggregate
with `OVER`. `sum` and `avg` of a finite `Float` are
[Float totals](#float-totals) on both targets. A `Decimal(p, s)` window sum
casts the result to `pg_catalog.numeric(p + 19, s)` when `p + 19 <= 65`.
A wider sum or a Decimal average stays PIE-B1004. These sums and averages
are NULL for empty and all-NULL frames.
A `count()` window with no partition or order key, and with no frame, a ROWS
frame or a RANGE frame without an offset, gives its result column no read to
stand on, so PostgreSQL and MySQL project SQL refuse it with PIE-B1004
(`window_key_missing`), while `count(x)` or `sum(x)` there stands
on its argument and emits, and a single file emits it, unframed as
`COUNT(*) OVER ()`. With no order key PostgreSQL and MySQL project SQL refuse a
RANGE offset first, for `count(x)` and `sum(x)` too, with PIE-B1003
(`range_frame_key_count_mismatch`), and a GROUPS frame is
PIE-S2104 at `check`. A SQLite project writes a keyless `count()` window in
the default frame only ([SQLite projects](#sqlite-projects)).
MySQL project SQL emits `count()` with a partition or order key, and
`count(x)` for a direct field of each type that PostgreSQL project SQL counts:
`Int`, `Float`, `Decimal`, `Text`, `Bool`, `Date`, `Timestamp` and `UUID`. It
counts the rows of the frame whose `x` is not None, so a `False` and an empty
text count. `min(x)` and `max(x)` accept a direct `Int`, `Float`, `Decimal`,
`Date` or `Timestamp` field. Both
PostgreSQL and MySQL retain the input precision and scale for a Decimal
window extremum and the finite binary64 representation for a Float extremum.
An empty frame gives zero for counts and NULL for extrema. MySQL may
widen a narrow integer extremum through a derived table, so Pietto
casts window extrema of `SMALLINT` and `INT` to `SIGNED`. Over a `rows` frame
of a window with an `order by`, its own or inherited, MySQL SQL of both modes
writes `MIN(COALESCE(x))` and `MAX(COALESCE(x))`, which keep the value and type
of `x`. MySQL 8.4 takes the extremum of the first order key, or of another
column or expression that it reads as that key, from the edge of such a frame
alone, and gives NULL where a NULL or no row stands there. Where a `rows` or
`range` frame leaves out the current row, as `rows between 3 preceding and 1
preceding` does, MySQL SQL of both modes writes an aggregate, `first_value`,
`last_value` or `nth_value` as
`CASE WHEN ROW_NUMBER() OVER w > 1 THEN ... END`, with `LEAD(1) OVER w = 1` for
a frame after the current row and `ELSE 0` for a count: over a relation of one
row that it reads as a constant, such as a row found by its primary key, MySQL
8.4 ignores such a frame and takes that row. For a direct signed `Int` field with an
in-range integer contract, a MySQL project can use `sum` and `avg` over
a window. The query computes the exact frame sum once. A second projection
checks both signed 64-bit bounds before converting it to SIGNED. Crossing
either bound fails the statement. The average casts each input to DOUBLE.
An empty or all-NULL frame gives NULL for both.
Aggregate windows do not accept `ignore nulls`, `respect nulls`,
`from first`, or `from last`; each reports PIE-S2104 rather than being omitted
from emitted SQL. PostgreSQL and MySQL
preserve an omitted frame: with `ORDER BY` its default is peer-inclusive `RANGE
UNBOUNDED PRECEDING` through the current row; without `ORDER BY` the whole
partition is the frame. In single-file MySQL SQL,
`sum` of an Int window returns DECIMAL and `avg` of an Int casts each
input to DOUBLE; a window `sum` of a `Decimal` whose argument has more than 46
digits and an `avg` of one with more than 61 are refused with PIE-B1000
([Aggregates and grouping](#aggregates-and-grouping)). A MySQL statement whose
windows add DOUBLE values [sets for itself](#mysqls-optimizer-switches) that
MySQL adds every frame from its own rows.
MySQL SQL, single-file and project, and the statement R2 refines from
project SQL, writes a `row_number`, `rank`, `dense_rank` or `ntile` result as
`CAST(ROW_NUMBER() OVER (...) AS SIGNED)`: MySQL returns each as
`BIGINT UNSIGNED`, so a binary operation over one, such as `rn - 5`, would
fail with MySQL error 1690 below zero, and a set of one beside a signed
operand would be `DECIMAL`. In a project the column stays a non-null
`my_bigint` from 0 to 9223372036854775807 and an operation over it is a
`my_signed_int`. A set column of a rank merges the operands' ranges: beside a
`BIGINT` column it is a `my_bigint`, and beside a `my_signed_int`, such as a
literal or a grouped `min` of an `INT` field, it is a `my_signed_int`, in
either order; a rank beside a `SMALLINT` or `INT` column is refused with
PIE-B1002 `set_column_storage_mismatch`. PostgreSQL's SQL is
unchanged.
Partition and resolved order items preserve source order, duplicates,
qualification, and direction. Over a single ungrouped input a window key can
name an input field or a row `let`, or compute a value from input fields
directly. For example, `row_number() window(partition by lower(category)
order by score + 1 desc, id)` has the same keys as naming the two expressions
with `let` and using those names. Selected windows, named windows, aggregate
windows and windows in QUALIFY share this rule.

A computed key can use literals, operators, conditional expressions, casts,
scalar built-ins and scalar `def` calls. After expanding `let` names and `def`
calls, a key that reads no input field, such as `3`, `-3` or `1 + 2`, or
uses an aggregate or `any(...)`, is PIE-S2103 at the window call.
A single file writes a computed
key's value in the window specification (`PARTITION BY ("category" <> 'x')`);
an EXPLICIT_MODULES project computes it in the stage before the window and
orders or partitions by that column. A computed key that may be None is
ordered as a nullable field key is. A grouped window, whose keys are GROUP BY
keys and aggregates, and a window over JOIN inputs, in single files and
projects, keep the field-only rule. Single-file MySQL refuses a computed Text
key (PIE-B1000, `MySQL does not support a computed Text window
key`): MySQL could compare such a value under the connection collation rather
than a column's. A two-database differential (PostgreSQL 18.6, MySQL 8.4.12)
of the other computed keys, single file and project, matched the expected
rows on both databases. In a single file over a known input row a binding's own
errors do not change this, except that a read of a name that PIE-S2329
refused reports nothing more and, otherwise, a binding with an error of its
own whose value is a name or a computed key value, such as `k = nosuch`,
`k = j` with `j = k` or `k = lower(nosuch)`, makes
the item an unknown field (PIE-S2102 `Unknown field: k`) beside that error. An
EXPLICIT_MODULES relation over a known input row checks no window that reads
a `let` binding of unknown type, such as `k = None` or
`k = coalesce(None, None)`, or with an error of its own: the relation fails closed
with that binding's error or with PIE-S2333 at the table or query. Over
an unknown input row a selected window that reads a `let` name is instead
PIE-S2103 at the window call, whatever the name's value: in a single file over
the row of a source without a shape, read with `from` directly or through a
chain of `from` inputs, and in an EXPLICIT_MODULES relation without JOIN
inputs also over the row of a table or query one of whose SELECT outputs has
an unknown type or an error.

```pietto
shape Member:
    id: Int
    group_id: Int
    review_year: Int
    level: Int

source members: Member = postgres.table("members")

def size_band(level: Int) -> Int: return 1 if level <= 2 else 2

query review_order:
    from members
    let off_year = review_year != 2024
    let band = size_band(level)
    select:
        id
        sheet_no = row_number() window(partition by group_id order by off_year, band, id)
```

The value of `lag`, `lead`, `first_value`, `last_value` or `nth_value` and a
`lag`/`lead` default is a direct field or a literal. DuckDB project SQL and a
PostgreSQL or MySQL single file write a literal as that value; PostgreSQL and
MySQL project SQL has no rule for one there and refuses it with PIE-B1003
(`window_value_not_admitted`): select the literal under a name in an earlier
table or query and read that column. A `let` name there whose
value is a field, such as with `k = amount`, is that field, and one whose value
is no field, such as with `k = amount + 1` or `k = 1`, is PIE-S2104 at the
call, naming the `let` (``value must be a direct field or Bool, Text, Int,
Float, or NULL literal, not the `let` name k``).
(Single-file `check` types an authored QUALIFY and its selected or hidden
windows; see [QUALIFY](#qualify).)
Window specifications recognize authored ROWS, RANGE, and GROUPS forms with
optional EXCLUDE:

```text
rows 2 preceding
rows between 2 preceding and current row
range 2 preceding
range between 2 preceding and current row
groups 2 preceding
groups between 2 preceding and current row
rows between 2 preceding and 2 following exclude current row
range current row exclude ties
groups current row exclude group
```

Bounds may use `unbounded preceding`, an expression plus `preceding`, `current
row`, an expression plus `following`, or `unbounded following`. Ranking,
distribution, `ntile`, `lag`, and `lead` remain frame-insensitive, and an
explicit ROWS, RANGE or GROUPS frame on them is PIE-S2104. `first_value`,
`last_value`, and `nth_value` are frame-sensitive and use a concrete Pietto
effective frame even when source omits one. A `GROUPS` frame requires an
`ORDER BY`; aggregate windows without one report PIE-S2104. In a selected
window, named windows included, and in a QUALIFY window, single-file and
project checks require each ROWS, GROUPS or RANGE offset to be, once `let`
names are inlined, a nonnegative `Int` literal up to 9223372036854775807
(PIE-S2104), since no target emits another offset; both also refuse a
literal `ntile` count, `lag`/`lead` offset or `nth_value` position above that
value (PIE-S2104), and PostgreSQL emission also requires those three to fit
signed `int32` (PIE-B1000 in a single file, PIE-B1002
`window_argument_out_of_range` in a project). The
result of `lag`, `lead`, `first_value`, `last_value` and `nth_value` has the
type of its value,
or of the `lag`/`lead` default when the value is `None`, an enum's included,
so in a single file a later relation may combine the column with a field of
that enum, as in `coalesce(previous, status)`. The value or default may have
an unknown nullability, as an earlier relation's computed column such as
`v = m + 1` has. The result of `first_value`, `last_value` and `nth_value` may
be null all the same, and so may that of `lag` and `lead` at an offset other
than the literal 0 without a default or with a nullable or `None` one. In
`lag(v, 0)` or `lag(v, 1, 0)` the result is null only where such a value is,
so its nullability is unknown too, and `explain` and the columns of `emit-sql`
call it `unknown`, as they call that of `v`; those columns for a DuckDB project
say true or false for both. PostgreSQL types a string literal value, such as `lag("b")`, only from a
default, so without one PostgreSQL emission writes it as `CAST('b' AS text)`.
Single-file `check` applies the same admitted-window checks to QUALIFY windows. RANGE offsets retain
unresolved Phase 64 type/arithmetic requirements. GROUPS uses canonical peer
groups; EXCLUDE is a removal-only membership filter after base-frame clipping.

Value/navigation modifiers occur between the call and `window`:

```text
previous = lag(value) ignore nulls window ordered
first = first_value(value) respect nulls window(order by id)
nth = nth_value(value, 2) from last ignore nulls window(order by id)
```

Omitted NULL treatment means `RESPECT NULLS`; omitted `nth_value` direction
means `FROM FIRST`. Modifiers belong only to the concrete function use and are
never inherited from a named-window template. `check` accepts these forms, but
unsupported backend combinations such as PostgreSQL/MySQL `IGNORE NULLS`,
`FROM LAST`, MySQL GROUPS with an offset bound, MySQL EXCLUDE CURRENT ROW,
GROUP or TIES, or the PostgreSQL EXCLUDE TIES frames below fail closed when SQL
is emitted: single-file `emit-sql` reports `PIE-B1000`, and project SQL
emission reports the table or query BLOCKED with `PIE-B1003`.

MySQL has no GROUPS frame. MySQL SQL of both modes writes a GROUPS frame whose
bounds are `unbounded` or `current row` as the RANGE frame of the same bounds,
which holds the same rows: without an offset both units take whole groups of
peers.

PostgreSQL 18.6 and 18.7 read `first_value`, `last_value` and `nth_value` with EXCLUDE
TIES as if every frame held the current row. Over a ROWS frame that leaves it
out they can give NULL or a wrong row, or fail with SQLSTATE XX000 (`cannot
fetch row before WindowObject's mark position`). PostgreSQL emission refuses
the calls that can go wrong, each over `rows ... exclude ties`:

| Call | Refused frame |
| --- | --- |
| `first_value(x)` | starts at `n following`, `n` at least 1, and can hold a row, but for `between 1 following and 1 following` |
| `nth_value(x, k)` | starts at `n following`, `n` at least 1, and can hold `k` rows; with `k` 1 or a query parameter as for `first_value` |
| `last_value(x)` | ends at `n preceding`, `n` at least 1, and can hold two rows |

Write `exclude group` instead: such a frame leaves out the current row, so it
keeps the same rows, and PostgreSQL reads it right. This affects no other
frame, GROUPS and RANGE ones included, and no aggregate window over the same
frame, and a DuckDB project emits all of these frames.

Each table or query body may declare query-local named-window templates with
`let`, among its lets after FROM and every JOIN and before `where`, `group by`
and `select`:

```pietto
shape Account:
    id: Int
    account_id: Int

source accounts: Account = postgres.table("accounts")

query ranked:
    from accounts
    let ordered = window(order by id)
    let per_account = window ordered(partition by account_id)
    select:
        id
        position = row_number() window ordered
        account_position = row_number() window per_account
```

Calls use a template directly or add missing local components monotonically:

```text
result = row_number() window ordered
result = row_number() window ordered(partition by account_id)
```

Empty roots and pure aliases use `let name = window()` and
`let alias = window base`. A window declared after `select`, where earlier
versions placed it, is PIE-P1000 with a suggestion to move it, and a window
anywhere else outside the lets, such as before FROM, between JOINs or after
`where`, is a syntax error (PIE-P1000). A window shares the let namespace of
its table or query: a window named like a value `let`, an input alias or, in an
EXPLICIT_MODULES project, a relation let of the same declaration is PIE-S2604
(`Duplicate query local name`) at the later of the two, while two windows of one
name stay PIE-S2110. Nor may a window, as a value `let` may not, take the name
of an input relation (the FROM binding and, with JOINs, also the FROM relation
and each JOIN's binding and relation) or of an input field (a field its
declaration gives the FROM input or a JOIN input): that is PIE-S2329
(`Let binding cannot shadow input relation` or `input field`) at the window, while a SELECT output name may repeat a window's.
Like a value `let`, a window reads only the value `let`
names declared before it: a read of one declared after it is PIE-S2330
(`Let binding cannot reference a later binding`) at the read.
Window references are query-block-local, forward/backward capable, and single-base;
duplicates, dangling references, cycles, and repeated inherited components
fail closed. Named declarations and uses preserve relation-local occurrence
identity in private IR and Project semantic provenance.
MySQL may preserve reachable source order; PostgreSQL uses stable base-first
ordering; exact inline fallback is used when native inheritance is not
representable. Unsupported target shapes fail closed without erasing semantic
provenance. Named windows do not cross relation blocks. Arbitrary nesting and
window expressions in unsupported clauses remain rejected.

## QUALIFY

Query blocks may add one inline `qualify expression` or an indented `qualify:`
block, whose lines are joined with `and` as in a `where:` block, after
`select` and optional `having`, but before relation `order by` and `limit`:

```pietto
shape Item:
    item: Text

source items: Item = postgres.table("items")

query top_items:
    from items
    select:
        item
    qualify row_number() window(order by item) <= 3
```

QUALIFY has its own expression grammar with the existing scalar precedence and
AST forms plus an inline-only hidden `WindowExpr`. Hidden named-window uses are
not accepted, and adding QUALIFY does not make window expressions legal in
WHERE, LET, GROUP BY, or the global scalar grammar.

In a single file, outer QUALIFY names resolve across the complete pre-window
input bucket and complete selected-output bucket. Under GROUP BY the
pre-window input bucket holds only the GROUP BY keys:
a key field, bare or qualified, and a `let` name that is a key or whose value,
also inside an `any(...)`, reads no other input field; any other input read is
PIE-S2102 (`Unknown field: price`). A query with aggregates and no GROUP BY is
one group without keys: its QUALIFY reads selected outputs and `let` names
that read no input field, and a hidden window there is PIE-S2103 (`a query with
aggregates and no GROUP BY admits no hidden QUALIFY window`). Over a source
without a shape these rules hold for the names of the fields the relation
reads, as its grouping reads them, and a name that a SELECT output has reads
that output: no collision with an unknown input field can be known there. An
aggregate is read through the selected output that computes it: an aggregate
call in a
single-file QUALIFY predicate is PIE-S2308 (`Aggregate count() is not allowed
in qualify clause; use it only as a direct aliased select projection`), with
or without GROUP BY; an aggregate window there stays legal. A unique selected
alias is bare-only and a qualified name remains input-only; duplicate outputs
retain their own diagnostics. Any collision of a selected output with a field
of the whole input, grouped or not, is ambiguous, including candidates that
evaluate to the same field, so no candidate wins; under GROUP BY or
aggregates the message offers the qualified name only when QUALIFY can read
it (`Ambiguous field: price is both the input field items.price and a SELECT
output; give the output another name`). A hidden window reads what a
selected window of the query reads and cannot consume a selected window
result: under GROUP BY, the selected keys and aggregates by their output
names. A name that such an output shares with an input field whose value it
is not, such as `cat` for `cat = max(price)` grouped by `cat`, is ambiguous
there too (PIE-S2102), in a hidden or a selected window. An aggregate window
without a JOIN also reads a key that is selected under its field's name by the
qualified name, as `max(items.price)` does for `price`; that of another output,
such as `items.n` for `n = count()`, is PIE-S2102 (`Unknown field: items.n`).
In a query without a JOIN a project reads all these names as a single file
does. Over a JOIN whose inputs share the field's name it is PIE-S2335 with the
qualified names, such as `Ambiguous field: cat; write a.cat or b.cat`, also
where the output is one of those fields; give the output another name. In an
EXPLICIT_MODULES project, the existing query-block rule remains:
only selected window results form QUALIFY's selected namespace. A hidden
window in a project query with aggregates and no GROUP BY, also over JOIN
rows, is the same PIE-S2103 as in a single file (`a query with aggregates and
no GROUP BY admits no hidden QUALIFY window`), at the call. A project
relation with JOIN inputs that mixes an aggregate with another projection
without GROUP BY (PIE-S2312) checks its QUALIFY by the single-file rules
above beside that error, also beside a refused `let:` clause or WHERE (see
PIE-S2312 in the [diagnostics](spec/diagnostics.md)).

An EXPLICIT_MODULES QUALIFY requires at least one selected or hidden window
computation. A single-file QUALIFY has no corresponding window-presence gate,
but its predicate and every hidden window reuse the scalar and Bool kernels; a
known nullable Bool is legal. SQL truth retains only TRUE and drops FALSE or
UNKNOWN. Completed EXPLICIT_MODULES semantics and private Query-block IR retain
QUALIFY, final relation ordering and output. Single-file Script IR also lowers an admitted
QUALIFY from its typed predicate and selected/input bindings; it is not an
automatic PIE-I1000 in `explain` or `emit-sql`. Project SQL emission
(`emit-sql --project`) keeps its separate query-block route.

## Modules and relationships

Module statements keep explicit declaration kinds, aliases and source order
(checked alone, as a single file, each is the PIE-S2708 warning):

```pietto PIE-S2708 PIE-S2708
from "shared/types.pietto" import (
    type UserId,
    shape User as SharedUser,
)
export type UserId, shape SharedUser
```

An import target is the path of another selected source of the project,
relative to the project root and written with `/` separators: no `./`, no
leading `/`, no `..` and no `\`. In a project that selects
`models/*.pietto`, `models/orders.pietto` imports `models/types.pietto` as
`from "models/types.pietto" import (...)`, never `from "types.pietto"`. An
unresolved target is PIE-S2701; when a selected path is what it may have
meant (relative to the importing file, with another letter case or a
different separator, or without `.pietto`), the message names it. A source
that `[sources]` excludes is not selected, so no module can import it.

In a package-root project (`schema_version = 4`), compiled by
`check --project` and `emit-sql --project`, a module imports from its own
package by the path of a module of that package relative to the package
directory, as its manifest lists it, and from a package that its package
declares in `[[dependencies]]` by `package:`, that dependency's namespace and
name, and the module's path in it, each separated by `/`:
`from "package:example/model/shop.pietto" import def large, relationship PlacedBy`.
Every kind crosses. A dependency of a dependency, the importing package itself
and a project-relative path are PIE-S2701, as is a target that two direct
dependencies spell (a namespace or name containing `/`), whose message names
each candidate; none is ever chosen. The message suggests only targets the
importing module can write. Elsewhere `package:` starts an ordinary path. See
[Compiling a package-root project](project-package.md#compiling-a-package-root-project).

The admitted kinds are `type`, `enum`, `shape`, `source`, `table`, `query`,
`def`, `relationship` and `constant`. An import must name the kind that the target exports: `shape customers` for an
exported `source customers` is PIE-S2705, which names the exported kind.
Re-exports chain through any number of modules. Module resolution preserves declaring identity, visibility, every collision,
dependency evidence, provenance and lineage; it never chooses a first or last
winner. These statements do not add wildcard imports (`def *` is PIE-P1000),
qualified calls such as `a.pos(x)` (PIE-S2103 says which import to write, then
to call `pos(...)`), or `constraint` and `derive` items (PIE-P1000).

An import cycle is PIE-S2703. While any module cycle exists, project checking
and emission stop before relation completion in every module; completion-only
diagnostics appear after the cycles are resolved. The existing module and
project contracts remain in [Projects and packages](project-package.md).

Shape-typed relationship predicates use the supplied-row form described in
[Named inputs and reusable relationship predicates](#named-inputs-and-reusable-relationship-predicates).
They preserve declared shape identity through imported source/shape aliases.
A module may export a relationship (`export relationship OrderCustomer`) and
another may import it (`from "models/a.pietto" import relationship
OrderCustomer`, or `relationship OrderCustomer as oc`), in either list form; a
re-export chains as any other. The relationship's body and parameter shapes
are checked once, in its module: a call in the importer, in `on`, WHERE,
SELECT or `any(...)`, binds its rows as a call of a local relationship does,
each row by the declaring module's shape identity (a source of a shape that
the importer declares itself has another shape, PIE-S2604), and the SQL is
the same as the local relationship's; a `concat` call in its body stays the
built-in also in an importer that declares a callable `concat`. An importer
need not import the parameter shapes to call it. A relationship that is not
exported stays private to its module; calling it, or an exported one that is
not imported, from another module is PIE-S2103 with the export and import to
write; when only a module that imports the calling one declares it,
PIE-S2103 says to move it to a module that both import, never to declare it
again; when the calling module imports the name under a kind that the
declaring module does not export, to write `relationship OrderCustomer` in
that import, whose PIE-S2705 names the kind; and when it already declares or
imports the name otherwise, to import it as
`relationship OrderCustomer as <name>`. A relationship import binding
that collides with a local declaration (a def or relationship included) or
another import binding is PIE-S2706 (`; import relationship OrderCustomer as
<name>`); a module's own def or relationship collides only with a def or
relationship import. A binding named like a built-in function, `Float`,
`Text` or `concat` included, is PIE-S2398. A def or relationship import or
export item that fails, or one along an import cycle (PIE-S2703), stops the
check before semantic analysis. In a package-root project a def or
relationship crosses packages by the same rules; through `0.2.4` a
PACKAGE_ROOT package module refused each def or relationship item with
PIE-S2707.
Their validation and callable-resolution errors use PIE-S2604. Old endpoint
metadata, source-bound one-line relationships and VIA paths are legacy forms:
the modern public parser refuses them, and `migrate` requests manual identity
review rather than guessing equivalent templates, row aliases or proof facts.

## Rewrite rules

Every emission keeps the authored forms that this page states unless its
caller asks for a rewrite rule set: `--rewrite-rules v1` in either
`emit-sql --project` form, or `rewrite_rules="v1"` in `compile_sql` and
`compile_all_sql` ([Python compile API](spec/python-compile-api-v1.md)).
`--rewrite-rules off`, the default, is the default compile.

- **Where.** A rule set applies to PostgreSQL 18.7 project emission only. A
  MySQL, DuckDB or SQLite emission with a value other than `off` is BLOCKED
  with PIE-B1003 `rewrite_rules_not_admitted` at the statement,
  beside its other blockers ([diagnostics](spec/diagnostics.md)). The option
  exists only in project `emit-sql`: a single file, `check` and `explain`
  report it as an unrecognized argument, and `compile_query`, `execute()`,
  bundles, saved results, jobs and relay take no such argument.
- **Output.** No JSON document gains a member. The text output of a VERIFIED
  result gains one line, `rewrite_rules: v1`, after its `literal_policy:`
  line.
- **Rule set `v1`.** It holds two rules, R1 and R3, below, applied in that
  order. A statement that the
  default compile does not verify keeps its default document, and so does a
  statement with no site that a `v1` rule proves, apart from the text line
  above. A site whose premises Pietto does not prove keeps its authored form,
  with no error, except premise (4) of R1, which Pietto cannot check: keep the
  option off when a source, such as a view that calls `random()`, may give two
  reads of one statement different rows. A rewritten statement that would pass
  the emission
  contract's SQL byte or generated-structure limit keeps the default
  compile's statement, never PIE-B1007. Each rewrite carries a certificate
  that an independent check re-reads, and the emission verifiers check the
  rewritten SQL; a refusal of either is an internal error and nothing is
  emitted.
- **Evaluation order.** Both rules first check the whole statement. A
  field can stand for a computation in a row `let` or an upstream query.
  Changing one filter can also change when another runs. To preserve
  errors, `v1` keeps the original statement whenever it cannot establish
  that the expressions are safe to evaluate in either order. This can
  skip an otherwise valid rewrite even in a different query block.
  The check admits field and result reads, literals and parameters,
  ordinary comparisons, Boolean operators, NULL tests, relation membership,
  unary plus and negative literals. It admits only direct ORDER BY names
  and only `count` among aggregates, within the existing signed 64-bit
  count domain. Arithmetic on fields, casts, scalar calls, computed order
  expressions, windows, set operations, VALUES, collect and unnest keep
  the original statement. The rules below further restrict their own sites.
- **Stability.** The option, its keyword and values, its text line and the
  PIE-B1003 detail are kept alpha
  ([alpha surfaces](spec/compatibility-policy-v1.md#alpha-surfaces)): a
  `0.2.x` release may change them. A rule set's forms, once released, change
  only by a correctness repair; new rules come as a new rule set, `v2`.

**R1: `not in` as guarded NOT EXISTS reads.** Its law, in the form of the
Phase64 route lock's semantic laws:

| Part | R1 |
| --- | --- |
| LHS | `x not in r` as the default compile writes it in a WHERE: `(x NOT IN (SELECT e.c FROM B AS e))`, `B` being `r`'s CTE or its source |
| RHS | `(NOT EXISTS (SELECT 1 FROM B AS e WHERE e.c = x) AND NOT EXISTS (SELECT 1 FROM B AS e WHERE e.c IS NULL) AND (x IS NOT NULL OR NOT EXISTS (SELECT 1 FROM B AS e)))`, three reads of the same `B` |
| Observation domain | the rows the WHERE keeps, with their multiplicities and values, NULLs included, and the errors the statement may raise |
| Premises | (1) the test is the WHERE's condition or a conjunct of it reached through `and` only, where FALSE and NULL both drop the row; (2) `x` is a field read or a literal written inline, which effect catalog v1 holds deterministic and unable to raise, never a placeholder (a bind-safe literal or a header parameter); (3) `r` is a source, or a chain of single-input projections from a source with only row-level `let` and WHERE stages. Every expression in that chain is a field read or an inline literal in effect catalog v1. No capture, subquery, JOIN, grouping, window, DISTINCT, ORDER BY, LIMIT, set operation or VALUES body occurs in the chain; (4) the source gives each read of one statement the same rows. The compiler cannot see whether it does: a table does, a view that calls a volatile function such as `random()` may not |
| Evidence | Proven by cases. For a row whose `x` is `v`, the LHS is TRUE exactly when `r` is empty, or `v` is not NULL and no `c` of `r` equals `v` and none is NULL; that is exactly when all three conjuncts of the RHS are TRUE. Where the LHS is FALSE or NULL the RHS is FALSE, and the WHERE drops the row either way, so the kept rows and their multiplicities are equal. The NULL guard may read `r` before any outer row reaches the test. Premise (3) ensures that the expressions it evaluates early cannot raise and, with premise (4), that all three reads see the same rows. The comparison uses the same `=` and NULL tests cannot raise. The bag/NULL oracle and an on/off PostgreSQL 18.6 differential observe it |
| Counterexamples | Without the NULL guards, `NOT EXISTS (SELECT 1 FROM B AS e WHERE e.c = x)` keeps a row when `r` holds a NULL, or when `x` is NULL and `r` has rows. Without premise (3), `r` ending in `order by k limit 1` over the rows `(k=1, c=5)` and `(k=1, c=NULL)`, with `x = 5`, is FALSE or NULL in every execution of the LHS, while its three reads may see the NULL row, then the 5 row, and keep the row. With an empty outer input and `where id % v == 0` in `r`, the NULL guard could divide by zero where the original test never reads `r` |

For example, with `let y = id % v` and `where y not in r`, an empty `r`
can let the original query skip the remainder. Evaluating the NULL guard
on `y` can divide by zero. The same risk applies to a sibling test such as
`where v not in r and id % v == 0`. Both statements keep their original SQL.

A `not in` in a SELECT item or under `or` or `not`, one whose `x` is a
computed value or a placeholder, and one whose `r` fails premise (3) keep the
default compile's form, as does every other test.

**R3: a DISTINCT over distinct input as a plain SELECT.** Its law, in the
same form:

| Part | R3 |
| --- | --- |
| LHS | a `select distinct` as the default compile writes it: `SELECT DISTINCT f1, ..., fn FROM i` |
| RHS | `SELECT f1, ..., fn FROM i`, the same block without `DISTINCT`; its ORDER BY and LIMIT stay |
| Observation domain | the result rows with their multiplicities and values, NULLs included, and the errors the statement may raise |
| Premises | the DISTINCT's input carries a key over fields that the DISTINCT compares, unique in every database state with NULLs equal, as DISTINCT compares them: the keys of a GROUP BY, the row of a `select distinct` below, the empty key of an input of at most one row (`limit 0` or `limit 1`), and their images through the operators that keep them, such as a projection that selects the key's fields or an inner JOIN that pairs two such keys. A key that rests on an authored `unique(...)`, which the data may violate, never serves, nor does a key whose origin the compiler cannot trace, a key that the selection drops, or the key that the removed DISTINCT itself gives |
| Evidence | Proven from the operators. GROUP BY and DISTINCT both compare NULLs as equal, so their keys, and the empty key of at most one row, hold with NULLs equal in every database state; with such a key among the compared fields no two input rows are equal on those fields, so the DISTINCT removes no row and every multiplicity stays. The statement-wide evaluation check also applies. Removing DISTINCT can otherwise let LIMIT skip an expression that the original comparison must evaluate. Each rewrite carries a certificate that cites the key, which an independent check re-reads; the emission verifier admits the plain SELECT only where a checked certificate names its site. The bag/NULL oracle and an on/off PostgreSQL 18.6 differential observe it |
| Counterexamples | A declared key: `orders` declares `unique(id)` but holds `(1, 'a')` and `(1, 'b')`, and `by_both` groups it by `id, name` with `n = count()`; `select distinct id` over `by_both` returns `id = 1` once, where a plain SELECT returns it twice. A key the selection drops: `select distinct n` over a relation grouped by `name` merges equal counts that a plain SELECT repeats |

A DISTINCT that no such key reaches keeps the default compile's form. The JSON
document of a statement that R3 rewrites differs from the default's only in
its `sql` and that SQL's `ranges`. In `v1`, a declared key of a GROUP BY's
input that survives the grouping hides a GROUP BY key of more fields, so
`select distinct id, name` over `by_both` keeps its DISTINCT although the
GROUP BY makes it redundant; and a GLOBAL aggregate's one row carries no key
yet, so a DISTINCT over it keeps its form.

## Diagnostics, IR, SQL, and output

Parser, semantic, IR, backend, and runtime diagnostic families remain
separate. Diagnostic codes, ordering, and source locations are stable public
behavior as described in [diagnostics](spec/diagnostics.md).

A single-file expression that nests more than 450 levels (see Expressions), in
a relationship predicate or a type `ensure` condition too, fails closed with
PIE-S2006 over that whole file; so does one in any file of a
`schema_version = 1` project, over the file that nests deepest. In a project, an
expression nested deeper than the compiler's recursion limit allows, such as a
WHERE of several hundred `and` conditions, fails closed with PIE-S2006 over one
whole file. A project reports it from `check --project` and, BLOCKED, from
`emit-sql --project`: for the module whose own syntax checks exceed the limit,
or, once the modules are analyzed together, for the module whose syntax, each
`def` call counted as its expansion, nests deepest, Project emission uses more
of the limit than project checking, so `emit-sql --project` can report PIE-S2006
for a project that `check --project` accepts; when planning or emitting the
selected `table` or `query` exceeds the limit, it reports it for the selected
module, also when the deep syntax is in a declaration it reads from another
module.

IR construction consumes successful semantic facts without reparsing or
mutating earlier stages. SQL backends consume IR and fail closed on unsupported
hand-built or unavailable shapes. Stable reviewed SQL bytes are owned by the
[golden fixture policy](spec/golden-fixture-policy-v1.md).

CLI JSON contracts are [CLI JSON v1](spec/cli-json-v1.md),
[project JSON v2](spec/project-cli-json-v2.md), and
[Semantic Metadata Artifact v1](spec/semantic-metadata-artifact-v1.md).
`pietto explain --lineage` reports each table's and query's column lineage,
JOINs included, in both modes ([column lineage](spec/lineage-v1.md)).

## Parameterized Decimal domain (Phase67 Slice06)

The shared type-argument rule accepts `Decimal(p, s)` with integer literals `1 <= p <= 65` and `0 <= s <= p`. This deliberately extends the previous precision ceiling of 38 at existing type sites and safe aliases. Plain `Decimal` and `Decimal()` still carry no parameter fact. Argument syntax and diagnostics are unchanged. A computed value has the type that [Decimal results](#decimal-results) states.

PostgreSQL and MySQL require the retained, storage and domain parameters to agree. MySQL additionally requires `s <= 30`. Language acceptance alone is not producer success. The private result adapter uses Decimal128 for p<=38 and Decimal256 for p=39..65; it does not infer parameters or widen the language domain from Arrow capacity.

## Timestamp and UUID source meaning

Builtin names alone do not supply temporal/UUID meaning to project SQL. The
one exception is `now()`, whose statement time has the civil `Timestamp`
meaning below. The compiler derives the approved closed meaning only for
exact verified source/type occurrences and retains it through the result
contract; source declarations and Arrow metadata cannot manufacture the
upstream evidence.

Civil Timestamp values are timezone-free proleptic Gregorian microseconds in
the inclusive interval `1000-01-01 00:00:00.000000` through
`9999-12-31 23:59:59.499999`; the last fractional bound applies only at that
final endpoint. UUID values preserve all 128 bits in standard big-endian order,
with no version restriction. The [project contract](project-package.md#emission-contract-values)
maps timestamps and UUIDs to Arrow microsecond timestamps and 16-byte
fixed-size binary for [DuckDB](spec/duckdb-arrow-route-v1.md#admission),
and to canonical text and 16-byte BLOBs for
[SQLite](spec/sqlite-project-v1.md#admission). Each route has its own
operation limits.

On PostgreSQL use `timestamp(6) without time zone` and `uuid`. On MySQL use
`DATETIME(6)` and `BINARY(16)`. These two targets admit carrying and
projecting these values, and a
source or derived `Date` too, `==`/`!=`, `count`, `count_distinct`,
`DISTINCT`, `GROUP BY`, and a window partition key, which compares by equality
as `GROUP BY` does. A direct equality key of an inner, left or right join
can also be a source field of these types or a `Date` column already
projected by a table or query, for example `day = date_of(ts)`.
MySQL also admits these keys in a
[project FULL JOIN](#mysql-project-full-join). Timestamp and Date
values of one carrier also compare with `<`, `<=`, `>`, `>=` and inclusive
comparison chains, in WHERE and in a JOIN ON condition alike, and order a
result or a window; they are also `min`/`max` arguments, whose result keeps
the carrier and admits NULL (MySQL `MIN` and `MAX` return `DATETIME(6)`,
microseconds kept, and `DATE`). UUID values of one carrier also compare
with `<`, `<=`, `>`, `>=` and inclusive comparison chains and order a result
or a window, by their 16 bytes compared as unsigned big-endian values: the
order of PostgreSQL `uuid_cmp`, of MySQL `BINARY(16)` byte comparison and of
Python `uuid.UUID`. A `Date` also compares with a `Timestamp`, and each of the
two with a `Text` literal ([how](#date-and-timestamp-literals)). `min`/`max` of
a UUID, PostgreSQL full joins on these keys, a RANGE frame offset
over a temporal or UUID order key, range relationships, timezone conversion,
parsing, and other casts remain unavailable (the latest earlier row is the
[backward asof JOIN](#backward-asof-join)); `min` and `max` refuse a UUID argument with
PIE-S2314 before emission.
