# Column lineage v1

`pietto explain --lineage` reports, for every table and query, what each
output column's value reads, which reads decide the rows, the path from
each read to the source fields it reaches, through JOINs, lets, relation
lets, upstream tables and queries, imported modules and packages, and the
declared rules of the data that the relation [relies on](#premises). It reads
the text as the author wrote it, in a project module as in a single file,
and only the names `check` resolved: it needs no dialect, no emission
contract and no database, and a query that a target refuses still has
lineage. Given an [emission contract](#physical-columns), it also names the
physical column of each source field. The JSON document is
`pietto.lineage.v1`. Project emission
[checks each plan against it](#check-in-project-emission).

```text
pietto explain --lineage PATH [--check-mode MODE] [--set NAME=VALUE] [--uses SOURCE.FIELD] [--format text|json|openlineage]
pietto explain --lineage --project ROOT [--module MODULE] [--emission-contract FILE] [--set NAME=VALUE] [--uses SOURCE.FIELD] [--format text|json|openlineage]
```

The Python call `pietto.compiler.lineage(path=None, *, project=None,
module=None, uses=None, emission_contract=None)` returns the bytes that
`explain --lineage ... --format json` prints.

## Status

The format, its text form, the OpenLineage form and `pietto.compiler.lineage`
are kept alpha ([alpha surfaces](compatibility-policy-v1.md#alpha-surfaces)):
a `0.2.x` release may add members, roles, transforms, hop kinds, `unknown`
reasons and proofs, and each change is listed in the release notes. The
[Semantic Metadata Artifact v1](semantic-metadata-artifact-v1.md) of
`explain` without `--lineage` describes the inputs and direct field reads
of written JOINs and local tables. Use `--lineage` to follow value and row
dependencies through them to their sources.

## Scope and exit codes

| Input | Relations |
| --- | --- |
| a file | its tables and queries, in declaration order |
| `--project ROOT` | the tables and queries of the root package's modules, in the order `emit-sql --project --all` emits them |
| `--project ROOT --module M` | the tables and queries of module `M`, which may be a dependency package's module |
| `--uses SOURCE.FIELD` | no relations: the readers of that field among every table and query of the file, or of the whole project tree with its dependency packages |

`--module`, `--emission-contract`, `--uses` and `--format openlineage` need
`--lineage`; `--module` and `--emission-contract` need `--project`; `--uses`
and `--format openlineage` exclude each other.
`--check-mode` keeps its file meaning, and `--set` changes a constant of the
file or, with `--project`, [of the project](../language.md#constants-in-projects).
A `--set` that a project refuses is in `cli_errors`, as for
`explain --project`. The Python call takes no constants. A project reads as
`explain --project` reads it ([dispatch](project-relation-columns-v1.md#dispatch)):
a `schema_version = 2` project or a `schema_version = 4` package root.

Exit 0 when the check passes, 1 when the source has errors (the document then
holds the diagnostics and `relations: null`), 2 for a usage or input error:
an unreadable file, a project configuration error, a `--module` that names no
module, an emission contract that cannot be read or bound, a `--uses` that is
not `SOURCE.FIELD` or names no source field.

`--uses` takes a source identifier and one field name separated by a dot.
Even for a source without a shape, `raw.select` is valid (`select` is a soft
keyword), while `raw.` and `raw.id.more` are invalid. If several modules
declare the source, Pietto lists every candidate and requires `--module`
before checking the field, even if only one shape declares it.

## Document

Canonical JSON: keys sorted, no spaces, ASCII (other characters as `\u`
escapes), one final newline.

| Field | Value |
| --- | --- |
| `format` | `"pietto.lineage.v1"` |
| `ok` | `true` when the check passed and the lineage was built |
| `mode` | `"file"` or `"project"` |
| `path` | file mode only: the path as given |
| `diagnostics` | the check's diagnostics in their existing objects: [CLI JSON v1](cli-json-v1.md) in file mode, [project JSON v2](project-cli-json-v2.md#diagnostic-object) in project mode; warnings are kept |
| `cli_errors` | `{kind, message, path}` objects: the command's own (`file_read`, `usage`, `internal_lineage_incomplete`), those of an emission contract (`emission_contract_read`, `emission_contract_schema`, `emission_selector`) and, in project mode, those `check --project` reports |
| `relations` | relation objects, or `null` when the check fails or the input is refused |
| `uses`, `readers` | with `--uses`, in place of `relations`: the field and its readers |

### Relation object

| Field | Value |
| --- | --- |
| `module` | project-relative module path; `null` in file mode |
| `package` | `{namespace, name, version}` of the declaring package, `null` outside packages |
| `kind` | `"table"` or `"query"` |
| `name` | declaration name |
| `location` | the declaration |
| `reads` | every authored read of the relation's own text, its relation lets included, exactly once, in source order |
| `outputs` | output objects in select order |
| `rows` | the relation's row roles, in source order |
| `premises` | the rules of the stored data that the relation relies on ([premises](#premises)) |
| `measures` | only where the relation reads a measure: how each is computed ([measures](#measures)) |

A location is `{path, line, column, end_line, end_column}`, as in a
diagnostic; in project mode `path` is the project-relative module path.

### Reads

A read is one authored occurrence of a name that reads a value: an input
field, a value `let`, a query parameter, an output of an upstream relation or
of the relation itself, a `scalar` or `in` read of a relation column, a
captured field. A relation name (after `from`, `join`, `in`, `for ... in`),
a row argument of a relationship call, a function name, a constant and an
enum member read no value and are not reads. Each read is
`{id, location, target}`; `id` is its position in `reads`. A `target` is:

| `kind` | Other fields |
| --- | --- |
| `source` | `module`, `package`, `source`, `field` |
| `relation` | `module`, `package`, `relation`, `output`: a table, query or relation `let`, or the relation itself (`order by total`) |
| `let` | `name` |
| `parameter` | `name` |
| `unknown` | `reason` |

`unknown` names a read whose origin is no source field:
`table_function_field_unrepresentable` (a field of a table-function input),
`collection_field_unrepresentable` (a field of an Unnest element or of a
`for` over a collected field), `relation_field_unrepresentable` (a name that
no output of a table or query names, which the check admits only when that
relation reads a source without a shape, so its row is unknown) or
`membership_column_unrepresentable` (an `in` test of a relation that has no
single known column, which emission refuses). Such a read reaches no leaf.

The builder fails closed: a read it cannot place makes the document
`ok: false` with one CLI error of kind `internal_lineage_incomplete` (a
defect in Pietto; please report it) and exit 2, never a document that leaves
a read out.

### Output object

For the type and nullability of an output, run `pietto explain` without
`--lineage`. Match the relation and select position. In a project, match
the module too. Read `columns[].nullability` in the
[project relation columns](project-relation-columns-v1.md) or
`output_schema.fields[].nullability` in a single file's
[semantic metadata](semantic-metadata-artifact-v1.md). Use project mode for a
JOIN that a model path makes, [`total(...)`](../language.md#totals-and-shares),
[subtotals](../language.md#subtotals-and-totals), a set operation or a `values`
body: single-file lineage traces them, but single-file metadata does not describe
them.

For example, `net = sum(amount)` and a measure defined as `sum(amount)`
both read `amount`. Their sums are non-null, even if all the amounts are
missing. A later `left join` that finds no matching group can yield
`None` for `totals.net`. All three values trace back to the same field.
See [a sum over no rows](../language.md#a-sum-over-no-rows).

| Field | Value |
| --- | --- |
| `name` | output column name; `null` for a computed item without an alias (PIE-S2304) |
| `position` | 0-based select position |
| `location` | the select item |
| `values` | the source-field leaves of the value, in read order: one per read (in a set operation, per operand; at a relationship call, per read of its body), leaf and transform, however many paths lead from the read to the leaf |
| `rows` | the output's own row roles: `window_partition`, `window_order`, the `order` of an ordered aggregate and the rows of a relation that a `scalar` read or a `collect` reads |

A value is `{leaf, transform, function, hops, location}`. `location` is the
authored read where the path starts; a set operation's column starts at the
operand that brings the value in. An `except` column has the values of the
first operand alone, whose rows it keeps; what the other operands read is in
the relation's `rows`. An operation on a collected list, `len(c.xs)` as well as
`sum(o.total for o in c.xs)`, reads the whole list: it has the leaves of
`c.xs`. An output that reaches no source field has values with `leaf: null`:
one for each aggregate or window call that reads no field (`count()`,
`row_number()`, or `grouping(k)`, which names a key and has no value of it, at
the call), with its `function`, and one for each output without a leaf of another table, query or relation let that it reads, with that
output's transform and function and the hop into it; with none of these (a
literal, a parameter) it has one `literal` value at the output. An output with
an `unknown` read and no leaf has no value, and neither has one that reads
only such outputs.

| `transform` | The leaf's value |
| --- | --- |
| `identity` | flows unchanged into a column of the same name |
| `rename` | flows unchanged into a column of another name |
| `computed` | is an operand of an expression |
| `aggregate` | is summarized by the aggregate `function` |
| `window` | is an argument of the window `function` |
| `conditional` | only decides a branch or a generator's test |
| `literal` | no leaf |

Along a path the stronger dependency wins: `conditional`, then `aggregate`,
then `window`, then `computed`; `identity` or `rename` is decided by the
output's name and the leaf's field. `function` is the outermost function of
the winning kind.

A leaf is `{module, package, source, field, physical}`, `physical` the
column that the [emission contract](#physical-columns) maps the field to,
`{namespace, relation, column}`, or `null`.

A hop is `{hop, name, module, package, location, read, output}`, from the
output towards the leaf; the leaf's own read adds no hop. `hops` lists the
hops of the value's paths in the relation's own text, the value lets and
relation lets they pass and the tables and queries they enter; each path's hop
into a table or query is its last: the path inside another table or query is
that relation's own (its object in the document, or with `--module`). The hop
into it names in `output` the output of that relation the path reads, by its
name there, and the path goes on at that output's `values` or `rows` with the
same leaf: a reader follows every hop, relation by relation, to the leaf.
`output` is `null` for a row role that the entered relation's own `rows` hold,
where the path goes on, and on a `let` or `relation_let` hop, whose path goes on
in the same list. Where several paths lead from one read to one leaf, each of
their hops is listed once.

An output lists every source field behind each of its reads, with the hops to
it. So the document can be far longer than the program: three tables of 60
columns, in which each column reads all columns of the table before through a
`let`, are 7 KB of text and give a document of 84 MB. The readers of one field,
with [`--uses`](#readers---uses), are a short one.

| `hop` | Enters |
| --- | --- |
| `let` | a value `let` of the same relation |
| `relation_let` | a relation `let` of the same declaration |
| `upstream` | a table or query of the same module |
| `import` | a table or query of another module of the same package |
| `package` | a table or query of another package |

The last three compare the module of the relation that has the hop with that of
the table or query that it enters, also where a path of an imported model leads
there.

A [recursive `let`](../language.md#recursive-relation-lets) adds one
`relation_let` hop for the written name. Its generated layers add no
hop. For a table walk, each vertex component takes values from the
corresponding seed and destination fields. In `as paths` the first
vertex of the path comes from the seed, subsequent vertices from the
destination. The source fields of an edge affect which rows are
reached. A bounded table walk uses `join` for these comparisons. A
distinct table walk and each table walk with `as distances` record
them among the `set_branch` inputs. In `as distances` over tables,
the vertex components are `group` keys and `distance` is an `aggregate`
of the generated depths. The compiler expands literal graphs to
literal values.

`location` is where the path leaves the current
text: the read it passes
(`read` is that read's id in the relation whose text holds it), or, for a
row role that an input carries in, the FROM, JOIN, set operand or test that
introduces the input (`read: null`).

A read of a [member or a path](../language.md#reading-members-in-queries) of a model has the
target `let` with the name that the query writes, such as `order_total` or
`customer.nation.n_name`. The values are those of the member's expression, whose `location` is in
the model, without a hop. A read in the text of a model has no `id`, so its hop into a table or
query has `read: null`. The JOIN of each path is a `join` role at the path's `on`,
and the key that makes a path reach one row is a premise with the proof `measure`.

### Row roles

A row is `{role, leaf, hops, location}`, `location` where the role is
authored or, for a role that another table or query carries in, the FROM,
JOIN, set operand or test that introduces it. Each read of a relationship's
body is a row of its own, at the call. A later read of the `let` or output that
holds the call is one read.

A `join` row also has three members, which describe the JOIN whose match the
read decides:

- `join_kind`: `inner`, `left`, `right`, `full`, `cross`, or `asof_` and the kind;
- `relationship`: `{module, name}` of the relationship whose body holds the
  read, or `null` for a read of the ON predicate itself or of the list of an
  `unnest`;
- `row_preservation`: the input
  [whose rows the JOIN keeps](#rows-that-an-inner-join-keeps), or `null`.

An ON can read an output that has `join` rows of its own. In the rows of the
JOIN with that ON they have the members of this JOIN.

A `group` row of a query with [subtotals](../language.md#subtotals-and-totals) also has
`grouping_sets`, whose `key` uses the first spelling in the GROUP BY.
`groups` lists the sets that group by that key and `totals` the sets that
leave it out. Each set lists its keys in the same spelling.

For example, if the model defines `zone = city`, then
`group by grouping sets((city, area), (zone))` reports one `city` key
with `groups` of `[["city","area"],["city"]]` and no totals for that key.
Both occurrences remain in `reads`. Qualifying a dimension or renaming
a field with a `let` also preserves the key. Different row bindings, model
paths, upstream columns and calculations can give distinct keys even when
they read the same source field. With only one grouping set, the key still
appears once and the `group` row has no `grouping_sets` member.

| `role` | The read decides |
| --- | --- |
| `join` | a JOIN's match or, for a JOIN with an `unnest`, what made the list |
| `filter` | a WHERE |
| `group` | a GROUP BY key |
| `having` | a `having` (`satisfying`) test |
| `qualify` | a QUALIFY test |
| `distinct` | the rows `select distinct` keeps: every leaf of the `values` and `rows` of every output, at the `distinct` keyword. In a set operation but `union all`, which rows are equal: what orders an aggregate of an operand, at the operand |
| `order` | an ORDER BY key |
| `limit_order` | an ORDER BY key of a relation that ends in LIMIT |
| `exists` | an `any(...)` or `exists` test |
| `in` | an `in` test against a relation |
| `set_branch` | a set operation: every column of each operand |
| `window_partition`, `window_order` | an output's window |

A relation's rows include the row roles of the tables, queries and relation
lets it reads, each with a hop to it, so that a query over a joined and
filtered query reports those JOINs and filters; those of another table or
query come as one row per role, leaf and clause that introduces it, a `join`
row also per `join_kind`, `relationship` and `row_preservation`, a `group` row also per
`grouping_sets`. A
relation's plain ORDER BY reaches no reader but a `collect` of it, whose
value keeps that order; an output's window and the order of an ordered
aggregate do, in the `rows` of each output that reads it. The rows of a
relation that an `any`, `exists` or `in` test reads come in as `exists` or
`in`, and those of a relation that a `scalar` read or a `collect` reads come
into that output's `rows` in their own roles, each at the test, read or
`collect` (`read: null`). A `group` row keeps its `grouping_sets` there and
in later reads of that output. Two keys that read the same field each give
it a row when their `grouping_sets` differ. A set operation but `union all` compares the
rows of its operands, so the outputs' own rows of each operand come into the
relation's rows at the operand, in their own roles, an `order` as `distinct`. A
JOIN with an [`unnest`](../language.md#nested-relations-collect-and-unnest) has a `join` row for each
leaf in the `values` and `rows` of the list, those of its order included, at the
argument of `unnest`. A read of a value, a let or an output in a clause
has that clause's role for each leaf it reaches. Rows with the same role
and role details, leaf and location whose paths start with the same hop,
whichever output it names, or with no hop, are one row with the hops of
each. So a collected value and the order it keeps give one row where they read
one leaf, and so do a window's value and its order, and outputs of
`select distinct` that read one leaf alike. A `scalar` read can give two rows of
one leaf, one for its value and one for a row of the relation that it reads:
only the hop of the value names the read.

### Premises

A premise is a [rule of the stored data](../language.md#data-rules) that the
relation relies on, by the name that `emit-sql --kind check` gives the rule.
The list has each rule once, as
`{kind, rule, module, package, subject, fields, proofs}`:

| Field | Value |
| --- | --- |
| `kind` | `"not_null"`, `"unique"` or `"check"` |
| `rule` | `SOURCE.FIELD.not_null`, `SOURCE.KEY` or the check's name. `emit-sql --kind check --name RULE` writes the SQL that tests it, in a project with `--module` |
| `module`, `package` | where the rule is declared, as for a relation |
| `subject` | the relation whose rows the rule constrains, by its name in that module |
| `fields` | the field, the key's fields, or the fields of `subject` that the check's relationship equates |
| `proofs` | what the relation relies on the rule for, one or more words of the next table, in its order |

| Proof | The relation relies on the rule because |
| --- | --- |
| `read` | a value or a row role of it, or a collection that it or a relation that it reads unnests, reads the field, whose NULLs are not looked for, or the field is one of a key by which a [plan of several SELECTs](../language.md#measures-of-several-relations-in-one-query) finds the rows of a measure again |
| `fan_out` | an aggregate would count a row twice if the key had duplicates, by a JOIN of the relation or by one of [a table or query that it reads](../language.md#each-stored-row-once). Over its own JOIN, `check` refuses an aggregate without such a key (`PIE-S2333`) |
| `measure` | a path of a [model](../language.md#models-paths-and-measures) would reach more than one row, or a measure count a row twice, if the key had duplicates |
| `ordered_value` | the order of a `first` or `last` would have ties |
| `total_order` | the order of a `limit`, a window or a `string_agg` would have [ties](../language.md#rows-that-tie-in-an-order) |
| `collect_order` | the order in which `collect` lists the rows of a relation let would have ties |
| `asof` | an `asof join` would have several latest rows |
| `row_preservation` | of a check alone: by it an INNER JOIN [keeps rows](#rows-that-an-inner-join-keeps) |

The keys are those that the proofs of `check` used, so the document has no
second opinion on them. A key that no proof uses is no premise, even where the
relation reads its fields, and a fact that holds for any data, such as one row
for each value of a `group by`, is none either. The rules of the sources come
first, in the order of [their declarations](../language.md#data-rules) and of
the project's modules, then the checks in that order, whichever module imports
another.

The premises are those of the whole relation and of no target: the fields that
its `values` and `rows` reach, those behind each collection that it, or a
relation that it reads, unnests, those of the keys by which it, or a relation
that it reads, finds the rows of a measure again, and the keys of its own proofs
and of those of each table, query and relation let that it reads, also of an
aggregate there whose output it does not use. A field of an unnested element is an `unknown`
read, which names no source field. The fields behind it stand in the premises and in
the `join` rows of the `unnest`. `emit-sql --kind check --name NAME` selects
[the rules that a query relies on](../language.md#the-rules-that-a-query-relies-on)
from the same proofs. In a single file they are the premises without the
checks. In a project they are those of one statement's SQL, which may leave out
a part that the relation does not use. On SQLite they add the keys that bound a
sum (`sum_bound`), and on PostgreSQL and MySQL the collation of each `Text`
field that the SQL compares, orders or groups, or whose letters it reads.

#### Rows that an INNER JOIN keeps

An INNER JOIN drops each row that has no match. Where a declared check says
that no row of one side is without a match, the JOIN's rows have
`row_preservation: {"input": NAME, "checks": [{module, name}, ...]}`: the JOIN
keeps each row of `input` that reaches it. `input` is an input of the JOIN, by
its name in the text that holds the JOIN. To find that text, follow the row's
hops from this relation's own text. Each next hop has its `location` in the text
that the one before enters. A `let` hop stays in the same text. A `relation_let`
hop enters the text of that `let`. A hop into a table or query goes on there, at
the `rows` of the `output` that it names, or at the relation's own `rows` where
`output` is null. The JOIN is in the text that no hop leaves. Where one row unites
several paths, each leads to such a JOIN. `checks` has every check that says so,
in the order of the premises. Such a check has the
[form](../language.md#data-rules) `from S` and
`ensure any(R(S, p) for p in P)`, and all of this holds of the JOIN:

- it is an `inner join`, not `asof`, and its ON condition is a call of `R` alone;
- its first argument is `input`, which reads the relation `S` that the check
  names, and its second reads `P`: each by the relation's name or by a relation
  `let` that is only another name for it, not through a table or query that
  reads it;
- a field of `S` for which the check admits None, as in
  `ensure S.f is None or any(...)`, is of a type without None, in a source, a
  table or a query;
- the JOIN adds the input that reads `P`, and no outer JOIN before it can leave
  `input` without a row; or the JOIN adds `input`, and only `from P` stands
  before it.

This says nothing of the other input: an order without a line is dropped by the
JOIN from its lines. So it is where both read one relation: with
`relationship Reports(e: Emp, m: Emp)` and a check that each employee has a
manager, `from emps` and `inner join r on Reports(r, emps)` keep each row of
`r`, and drop each row of `emps` to whom nobody reports. `null` says that these
conditions do not all hold, not that the JOIN drops a row. No SQL and no result
depends on a check, so test it before you rely on it.

### Measures

A table or query that itself reads a measure of a
[model](../language.md#models-paths-and-measures) has the member `measures`, the one that
`emit-sql` gives its SQL, with the members listed [there](project-cli-json-v2.md#measures): the
SELECTs that compute its measures, whose rows each reads, the paths and the keys that it relies on,
and which measures add up over the groups. In a file each `module` is null. Any other relation has
no such member: a query over a table that reads a measure finds the plan at that table, and a
measure that a relation `let` reads is in none.

The plan is chosen by `check` from the text and the declared keys, and is the same for every target.
The plan remains visible even if emission fails. For example, a MySQL
plan can require [a second read](../language.md#mysql-relations-that-a-statement-reads-twice)
of an `intersect` or `except` without a `Float`.

## Readers (`--uses`)

`uses` is the resolved leaf, `{module, package, source, field, physical}`. `readers` lists
every value and row role of every table and query that reaches it, in
project authority order and then source order, as
`{module, package, kind, name, output, transform | role, location}`: a value
names its `output` and `transform`, an output's row its `output` and
`role`, and a relation row `output: null` and its `role`. `location` is in
the reader's own text: the read where a value's path starts, where a row
role is authored, or, for a role an input carries in, the clause that
introduces the input (for a `scalar` or `in` read, the read). What a member of a
[model](../language.md#reading-members-in-queries) or the `on` of a path reads is in the
text of the module that declares the model.
[`pietto package update`](../project-package.md#what-a-new-version-changes)
lists the same objects for each field that a new version of a package changes.

## Text form

One block per relation: `[module] kind name`, then one line per output,
`name <- transform[(function)]: source.field via hop name, ...; ...` (a
value without a leaf is `transform[(function)] via ...`), one
`rows:` line, `role: source.field via ...; ...` (`join kind relationship:`
for a JOIN, with `(keeps input by check, ...)` before the colon where checks
say that it keeps rows, and `group key in 2 of 3 sets:` for a key of subtotals), and one
`premises:` line,
`rule (proof, ...); ...`; an empty list is `none`. A relation that reads a measure
has one line more, `measures:` and the [member](#measures) as canonical JSON (in the form of
`--format json` where the file name of a module is not UTF-8), as in the text form of
`emit-sql --project`. The text names no hop's
`output`: hops of one list that differ only in it are written once. A leaf of
another module is written `module/source.field`, a rule `module/rule`, and a
leaf that the emission contract maps `source.field [namespace.relation.column]`.
With `--uses`: the line
`uses source.field`, then one line per reader,
`[module] kind name[.output] transform-or-role [path:]line:column`. The path is
there only for a place in another module than the reader's, which is what a
member or a path of an imported model reads:
`report.pietto query flags.big computed model.pietto:21:11`.
A control character in a name, a line break included, is written as an escape
(`\n`), so that no name starts a line of its own.
Diagnostics and errors go to stderr, as `check` writes them.

## OpenLineage form

`--format openlineage` prints one JSON array, one entry per relation, the
column lineage dataset facet of OpenLineage 1-2-0:
`{"dataset": {"namespace": "pietto", "name": "<module>/<kind>/<name>"},
"facets": {"columnLineage": {"_producer", "_schemaURL", "fields", "dataset"}}}`.
`fields` maps each named output to its `inputFields`, `dataset` lists the
relation rows' fields; an input field is `{namespace: "pietto", name:
"<module>/<source>", field, transformations}`, one per leaf with each distinct
transformation once (in file mode without the `<module>/`). A field that the
emission contract maps is its physical column instead: `namespace` is the
contract's target family, `name` `<namespace>.<relation>` and `field` the
column. The facet has no place for the premises and the measures, so this form leaves them out.

| Lineage | OpenLineage `type`/`subtype` |
| --- | --- |
| `identity`, `rename`, `set_branch` | `DIRECT`/`IDENTITY` |
| `computed`, `literal`, `window` | `DIRECT`/`TRANSFORMATION` |
| `aggregate` | `DIRECT`/`AGGREGATION` |
| `conditional` | `INDIRECT`/`CONDITIONAL` |
| `join` | `INDIRECT`/`JOIN` |
| `filter`, `having`, `qualify`, `exists`, `in` | `INDIRECT`/`FILTER` |
| `group`, `distinct` | `INDIRECT`/`GROUP_BY` |
| `order`, `limit_order` | `INDIRECT`/`SORT` |
| `window_partition`, `window_order` | `INDIRECT`/`WINDOW` |

Pietto writes the facet only; sending it to a lineage server is the
caller's pipeline.

## Physical columns

`--emission-contract FILE` names a project-relative
[emission contract](../project-package.md#emission-contract-values), of any
target that `emit-sql --project` takes. The command reads and binds it as
emission does, with the same errors, but emits nothing, so a query that the
target refuses has its physical columns too. The target is the one that the
contract declares; there is no `--dialect`, so a contract whose `target`
cannot be read or names no such family is refused with the errors of its
`format` and `target` alone: how its sources are read depends on the family. A
field or a whole source that the contract leaves out has `physical: null`. A
premise scoped to one expression names a site of one statement's plan: its
source, its value and that its key takes such a scope are checked, and its
site is not. Without the option every `physical` is `null`; nothing else in
the document depends on it.

## Check in project emission

`emit-sql --project`, its batch form, `compile_sql`, `compile_query`,
`export-dbt` and `export-cube` emit a statement only when its plan and its
lineage agree. After a statement passes every other check, the compiler
follows the plan's own record of where each output's value comes from down to
the source fields and compares them with the source fields that the lineage
finds for that output. Any difference, a missing field as well as an extra one,
is BLOCKED with `PIE-B1008` `internal_lineage_mismatch` at the statement: a
defect in Pietto, in the plan or in the lineage; please report it. Rows are not
compared, and a single file, which has no plan, is not checked. The comparison
builds no lineage document and does not read the `values` of one: it finds the
source fields of each column once, for all its readers and all statements of a
batch, so that its work grows with the length of the project's text and of the
plan. Pietto's own tests hold those fields equal to the leaves in the document's
`values`.

## In the editor and in exports

The same lineage serves three more places, each alpha under its own page.

- [`pietto lsp`](../editor-lsp.md) shows on an output's name the source fields
  its `values` read, on the first line of a table or query its premises, and
  answers references of a source field with the readers' locations that
  `--uses` lists.
- [`export-dbt --lineage`](dbt-export-v1.md#column-lineage) writes each output's
  `values` and `rows`, without hops, locations and the details of a role, into
  the model column's `config.meta.pietto.lineage`, and the relation's
  `premises` into the model's `config.meta.pietto.premises`.
- [`export-cube --lineage`](cube-export-v1.md#mapping) writes the same into each
  dimension's `meta.pietto.lineage` and the cube's `meta.pietto.premises`.

## Example

```pietto
relationship OrderCustomer(order: Order, customer: Customer):
    order.customer_id == customer.id

check has_buyer:
    from orders
    ensure any(OrderCustomer(orders, c) for c in customers)

query region_sales:
    from orders
    let buyer = customers
    inner join buyer on OrderCustomer(orders, buyer)
    where orders.amount > 0
    group by buyer.region
    select:
        region = buyer.region
        sales = sum(orders.amount)
    order by sales desc
```

```text
query region_sales
  region <- identity: customers.region
  sales <- aggregate(sum): orders.amount
  rows: join inner OrderCustomer (keeps orders by has_buyer): orders.customer_id; join inner OrderCustomer (keeps orders by has_buyer): customers.id; filter: orders.amount; group: customers.region; order: orders.amount
  premises: orders.customer_id.not_null (read); orders.amount.not_null (read); customers.id.not_null (read); customers.region.not_null (read); customers.customer_key (fan_out); has_buyer (row_preservation)
```

The shape of `customers` declares `customer_key = unique(id)`: without it an
order could match two buyers, and `check` refuses the sum.

`--uses orders.amount` lists three readers: the filter, the `sales` value
(`aggregate`) and the ORDER BY key that reads `sales`.
