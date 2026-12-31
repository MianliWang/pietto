# Request v1

A request asks for the measures of one [model](../language.md#models-paths-and-measures) by some of
its dimensions, as a JSON document in place of a query in a module. `emit-sql --request` and
`compile_request` write its SQL. They read the project and the contract, open no database and start
no server.

```text
pietto emit-sql --project ROOT --request FILE|- \
    --dialect {postgres,mysql,duckdb,sqlite,snowflake,bigquery,trino,redshift} --emission-contract FILE \
    [--literal-policy {preserve,bind-safe}] [--rewrite-rules {off,v1,v2}] \
    [--set NAME=VALUE] [--format {text,json}] [--output FILE]
```

`FILE` is a path from the working directory, and `-` reads standard input. `--request` stands in
place of `--module`, `--kind` and `--name`; `--all` does not take it.
The same document can supply a PostgreSQL
[dbt SQL model](dbt-export-v1.md#fixed-reports) or a
[Cube report](cube-export-v1.md#fixed-reports) for PostgreSQL or SQLite.

## Status

`--request`, the format `pietto.request.v1`, `compile_request` and the owner and source record of a
request in the emission document are kept alpha
([alpha surfaces](compatibility-policy-v1.md#alpha-surfaces)): a `0.2.x` release may add members, and
each change is listed in the release notes.

Pietto 0.2.10 can also emit [offline warehouse SQL](warehouse-sql-v1.md)
for direct model requests in the supported query subset. The same
`request.sources` and `measures` rules apply.

## Fixed report metadata

For an export with `--request` or `--fixed-member`, the enclosing `pietto` metadata gives
the requested `module`, `kind: request` and the report's unprefixed
`name`. Its `request` mapping contains the following fields.

| Field | Meaning |
| --- | --- |
| `format`, `model` | `pietto.request.v1` and the model named by the request. |
| `sha256` | SHA-256 of the supplied or generated request bytes. The same request can compile differently after project, contract or setting changes. |
| `fixed_member`, `fixed_request` | Only with `--fixed-member`. The selected name and the complete generated request document. |
| `grain` | The output labels of the requested dimensions in order. An empty list denotes the whole group. |
| `columns` | Each emitted column's `label`, `logical_type`, `nullable` and target `representation` in output order, before display conversions. |
| `measures` | The emission's [measure plans](project-cli-json-v2.md#measures), including any `rollups` for selected model measures, or null when absent. |

One output may have several contributing branches. Read all its
`additive` and `overlap_keys` entries together with `totals` and
`total_by`. For example, a global total has an empty list of grouping
keys. An additive input to a ratio gives no permission to sum the ratio.
Keep the original project and request for changes to filters or grain.

### Generate a report for one member

Both exporters accept `--module MODULE --name MODEL
--fixed-member MEMBER`. Choose a model declared and exported by a root
project module. Omit `--request` and `--kind`. The member is one name.
The compiler looks it up in the checked model, without parsing the
selector as an expression. A missing or ambiguous member is refused.
To select a raw field or group by a dimension alone, use `--request`.

The [catalog](semantic-catalog-v1.md) gives the fields of each key in
order. A strict key has no nullable fields. For a model or path endpoint
the exporter uses the first non-empty strict key in catalog order.

| Selected member | Dimensions of the generated request | Measures |
| --- | --- | --- |
| Measure | The model key | The measure itself |
| Declared dimension | The model key followed by the value of that dimension | None |
| Named strict key | All fields of that key | None, giving distinct tuples |
| Path | The model key followed by the target key, with target labels `<path>_<field>` | `matched_rows = count(<path>.<first target key field>)` |

A dimension report keeps each key beside its value, even when that
value is null or several keys have the same value. A path report
gives one row per endpoint pair. An unmatched left row
has a null target key and `matched_rows` of zero. Each match contributes
one when the keys hold. The report supplies neither a join definition
nor permission to sum a measure across repeated left keys. Validate the
declared keys on the source data.

The generated document contains `format`, `module`, `model`, `dimensions`
and `measures`, including an empty array for a key or dimension report. Its bytes are
UTF-8 JSON with sorted keys, no spacing between tokens and no trailing
newline. Pietto checks the generated module against the original opened
project, package and contract inputs with the same constant settings.
Both the request compiler and exporter must accept it before any output
is written. A missing required key is a selector error. A generated
label that clashes with a field or another output is a query error.
Locations in the generated document use the path `--fixed-member`.
To supply another grain, choose aliases or add filters, use an explicit
`--request`.

## The document

```json
{
  "format": "pietto.request.v1",
  "module": "models/sales.pietto",
  "model": "lineitem",
  "dimensions": [
    "month = date_trunc(\"month\", order.o_orderdate)",
    "order.customer.c_mktsegment"
  ],
  "measures": ["revenue"],
  "where": ["year(order.o_orderdate) == 1995"],
  "having": ["revenue > 1000"],
  "order_by": ["month", "c_mktsegment"],
  "limit": null
}
```

| Member | Value |
| --- | --- |
| `format` | `"pietto.request.v1"`; required |
| `module` | the module that exports the model, as an import of the root package writes it, `package:` included; required |
| `model` | the name of the model there; required |
| `dimensions` | what each row stands for, which no measure is: a name such as `c_mktsegment` or `order.customer.c_mktsegment`, which is the column's name by its last part, or `name = value` |
| `measures` | the other columns, each as an item of `select`: a measure, or `name = value` over measures and aggregates. One of them, or of `having`, holds a measure or an aggregate |
| `where` | conditions on the rows of the model's relation; all must hold |
| `having` | conditions on the groups; all must hold. It needs an item in `dimensions` and one in `measures` |
| `order_by` | each as an item of `order by`, over the columns of the request: `"month"`, `"revenue desc"`, `"month nulls first"` |
| `limit` | an integer, or `null` for every row |

The last six may be left out; one item in `dimensions` or `measures` is needed. Each item is one item
of the [language](../language.md#reading-members-in-queries), on one line, and is read alone: it can
neither end its clause nor add another. Spaces around it mean nothing. Values stand in the items as
literals. The document is UTF-8 without a byte-order mark, at most 1 MiB, and has no other member. The query below
has the limits of a module: 1 MiB, where each item stands on a line of its own and a dimension on two or
three, and 200,000 tokens.

## What it means

The document above is this query, in a module of the project that has nothing else:

```text
from "models/sales.pietto" import model lineitem

query request:
    from lineitem
    let month = date_trunc("month", order.o_orderdate)
    where:
        year(order.o_orderdate) == 1995
    group by:
        month
        order.customer.c_mktsegment
    select:
        month
        order.customer.c_mktsegment
        revenue
    having:
        revenue > 1000
    order by:
        month
        c_mktsegment
```

- It is checked and compiled as any other query, with the same options, and every rule of the language
  holds: a `limit` needs an [`order by` that decides which rows stay](../language.md#rows-that-tie-in-an-order).
- Without `measures` the query is `select distinct` over the dimensions, one row for each combination
  that occurs. A field over a path to many rows needs a measure beside it (PIE-S2906).
- Without `dimensions` the result is one row.
- The `name` of a dimension may be that of a path, as in `customer = customer.c_mktsegment`: `customer` is then the
  dimension, and `customer.c_custkey` still reads the path. The name of a field of the model's relation is
  refused (PIE-S2329).
- The messages are those of the query. Where one speaks of a GROUP BY key, that is an item of `dimensions`;
  where it advises a second query, write that query in a module.
- The whole project is checked: an error in any module blocks the request.
- A request reads one model, its paths and the built-in functions. It cannot import a `def`, a constant or
  a second model: define what it needs as a member of the model.
- A project that has a file `$request.pietto` cannot take a request (`project_path`).
- `emit-sql --kind check` lists the [facts that a statement relies on](../language.md#the-rules-that-a-query-relies-on)
  and takes no `--request`. To see them for a request, write it as a query of a module.

## The result

The document is the [emission document](project-cli-json-v2.md#emit-sql-result) of that query, with
three differences:

- `request.owner` is `{"request": PATH, "model": {"module", "name"}}` in place of
  `{"module", "kind", "name"}`, where `PATH` is the path as given, or `-`;
- the last entry of `request.sources` is `{"request": PATH, "sha256", "byte_count"}`, for the bytes of the
  request;
- each location in the query has the path `PATH`, and the line and the column of the text in the
  request, where an escape such as `\"` counts as its characters. What stands for several items, such as
  the whole query, has the range that holds them.

An error of an item, such as an unknown name, is a diagnostic there, and the status is `BLOCKED`. After a hundred errors
of syntax no further item is read. A document that is no request is `INPUT_REJECTED` with the CLI error
`request_input` and exit 2:

- malformed JSON, a member that the format has not or that stands twice, a value of the wrong type, an item that is empty, stands
  on several lines or holds several items, a computed dimension without a name, `having` without a dimension or
  a measure, `measures` that aggregate nothing, and a measure in `dimensions` alone: the message ends with the line and
  the column. An error of the query comes before the last two and is `BLOCKED` with its own code. Beside `dimensions`, a field
  in `measures` that is none of them is PIE-S2318. A measure under a new name in `dimensions`, as `x = order_total`, is
  PIE-S2308, or PIE-S2909 if it takes a [total](../language.md#totals-and-shares);
- a document that lacks a member, is no UTF-8, nests deeper than 128 levels, holds a number of more than 4,300 digits,
  or is larger than it or its query may be, and a file or standard input that cannot be read: the message has
  no place.

`--output` refuses to replace a request that is given by its path (`output_path`). It cannot know the file behind
standard input: `--request - --output ask.json < ask.json` replaces it.

## Python

```python
from pietto.compiler import compile_request

compile_request(project, *, request, dialect, emission_contract,
                literal_policy="preserve", rewrite_rules="v2",
                constants=None) -> SqlEmission
```

`request` is a path (`str` or `os.PathLike[str]`) or the bytes of the document. A path gives the bytes that
the command writes, by the [equality law](python-compile-api-v1.md#equality-law); bytes give those that it writes for `-`.
To run a request, write its query in a module and [compile that](../execution.md).
