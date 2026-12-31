# Semantic catalog v1

`pietto describe` lists the [models](../language.md#models-paths-and-measures) of a file or
project: the relation of each with its keys and fields, each path with the key that
proves how many rows it reaches, each dimension with its type, and each measure with its
type and grain. It shows what `check` found. It needs no dialect, no emission contract and
no database, and starts no server.

```text
pietto describe FILE [--format text|json]
pietto describe --project ROOT [--module MODULE] [--model NAME] [--format text|json]
```

## Status

The command, the format `pietto.catalog.v1` and its text form are kept alpha
([alpha surfaces](compatibility-policy-v1.md#alpha-surfaces)): a `0.2.x` release may add
fields and member kinds, and each change is listed in the release notes.

## Scope and exit codes

A file lists its own models. A project lists those of the root package's modules, in the
order of the modules and, in each, of the source; `--module` may also name a module of a
dependency package. `--module` and `--model` are exact, and a model must match both.
They need `--project`.

| Exit | When |
| --- | --- |
| 0 | the check passes; a file or project without a model has `models: []` |
| 1 | the file, or any module of the project, has an error: `models` is `[]` and `diagnostics` holds what `check` reports |
| 2 | a usage error, an unreadable file, a project configuration error, or a selector that matches no model (`catalog_selector`) |

The whole project is checked whatever the selectors, because a model reads the models of
other modules.

## Document

| Field | Value |
| --- | --- |
| `format` | `"pietto.catalog.v1"` |
| `status` | `"ok"`, or `"error"` for exit 1 and 2 |
| `models` | model objects |
| `diagnostics` | the check's diagnostics, warnings included: the objects of [CLI JSON v1](cli-json-v1.md) for a file, of [project JSON v2](project-cli-json-v2.md#diagnostic-object) for a project |
| `cli_errors` | `{kind, message, path}`: `file_read`, `catalog_selector` and the kinds that `check --project` reports |

A usage error that the command line itself has is on stderr, with no document.

### Model object

| Field | Value |
| --- | --- |
| `module`, `name` | the module that declares the model, `null` in a file, and its name there |
| `exported` | whether the module exports it |
| `relation` | `{module, kind, name}` of the source, table or query, where it is declared |
| `keys` | `{name, fields, strict}`: each `unique(...)` of a source's shape in its order; for a table or query the keys that the check derives, with `name: null` and their fields in no promised order. `strict` says that no field of the key may be None. A relation of one row at most has a key without fields |
| `fields` | `{name, type, nullable}` in order; `null` for a source without a shape |
| `members` | member objects in source order |
| `location` | the place of the model's name: `{path, line, column, end_line, end_column}` |

`type` is the type as Pietto writes it, such as `"Decimal(15, 2)"`, and `null` where the check
knows none. A field that comes unchanged from a shape has the type that the shape writes, with
its arguments, such as `"Timestamp(tz=\"UTC\")"`; any other field, and a member, the type that the
check found, without such arguments. So has a field of `except` where the operands together have
another type than the first one: `Decimal(15, 2)` and `Decimal(20, 2)` give `"Decimal(20, 2)"`.
An alias shows the type that it stands for. `nullable` is `true`, `false`, or `null` where the
check does not compute it.

A measure that puts a `round` around an average or a quotient, as
`round(lines.mean, 2)`, can have other digits here than in a query. The query computes the
[one rounding](../language.md#one-rounding) of the exact value, and `columns` of its document has
the type of the result.

### Member object

Each has `kind`, `name` and `location`, the place of its name.

| `kind` | Other fields |
| --- | --- |
| `path` | `target`: the relation it reaches, `{module, kind, name}`; `cardinality`: `"one"` when a row of the model's relation reaches one row of it at most, else `"many"`; `proof`: the key `{name, fields}` of the target that the condition fills, `null` for `many`; `reverse` and `reverse_proof`: the same for a row of the target and the key of the model's relation |
| `dimension` | `type`, `nullable`, `expression` |
| `measure` | `type`, `nullable`, `expression`, `grain`, `aggregate`, `empty`, `references` |

- `expression` is the text of the definition on one line, as `pietto fmt` spaces it and
  without comments.
- `grain` is `{relation, key}`: the relation whose rows the measure counts once each, and its
  first strict key, or `null` for that key where it has none. A measure whose parts count the
  rows of several relations, such as `lines.revenue / order_count`, or those of one relation
  behind two paths, has `grain: null`; its `references` lead to the grain of each part.
- `aggregate` is the function of a measure that is one aggregate call, else `null`, and `empty`
  what that call gives where no row gives it a value: `"0"` for `count`, `count_distinct` and
  `sum`, `"false"` for `any`, `"true"` for `all`, and `null` for None. An expression
  is computed from the values of its parts, and a quotient of measures is
  [None where it divides by 0](../language.md#quotients-of-measures).
- `references` are the members that the definition reads, each once, in reading order:
  `{module, model, name, path}`, `path` being the names of the paths that lead there.

A path is always optional: a dimension that reads a field through it may be None, whatever the
shape says.

## Text

The text form has the same tree without `aggregate`, `empty`, `references` and the places:

```text
model.pietto model lineitem: source lineitem (base.pietto)
  key line_key(l_orderkey, l_linenumber)
  field l_orderkey: Int
  field l_linenumber: Int
  field l_extendedprice: Decimal(15, 2)
  field l_discount: Decimal(15, 2)
  path order: source orders (base.pietto), one by order_key(o_orderkey); reverse many
  measure revenue: Decimal(38, 4) = sum(l_extendedprice * (1 - l_discount)); grain lineitem by line_key(l_orderkey, l_linenumber)
```

Errors and diagnostics go to stderr as `check` writes them.
