# Pietto Cube export v1

## Status

The [alpha policy](compatibility-policy-v1.md#alpha-surfaces) applies to
this command, its selectors, mappings, YAML bytes and refusal rules. A
`0.2.x` release may change any of these and records each change in its
release notes. The [support matrix](support-matrix-v1.md#features-by-target)
gives the tested versions. Pietto never connects to Cube or a database
during export.

## Command

```text
pietto export-cube --project ROOT --emission-contract FILE
                   [--set NAME=VALUE] [--time-dimensions]
                   [--module MODULE] [--kind {source,table,query}] [--name NAME]
```

The PostgreSQL 18.6 contract is read as for
[project emission](project-cli-json-v2.md#project-invocation). For example,
to export only a query named `recent_orders`, run

```sh
pietto export-cube --project shop --emission-contract contract.json \
    --kind query --name recent_orders
```

`--set` changes a [constant](../language.md#constants-in-projects) as it does
for `emit-sql --project`: the value is in the SQL of the cubes that read it.

All supplied selectors must match exactly. Module paths are logical paths
in the root package. With no selectors, export includes root sources and
the root's tables and queries, including sources no statement reads. A
selected source needs a contract mapping with `relation_rows`. The mapping
must include every declared field exactly once, in declaration order, even
for `--kind source`. A missing mapping or an empty, partial or reordered
field list gives `cube_input` (exit 2) and no YAML. A shape with only
constraints has no columns to export. Selection does not add cubes from
dependencies. No match is a selector error.

Physical identifiers, field representations and nullability must satisfy
the same PostgreSQL requirements as a query reading the source. Source
export describes a table without reading it. Only statement emission
requires the `read_only_object` and `row_domain_matches` premises.

Success writes one complete YAML document to standard output and exits
with 0. The command has no JSON mode or output directory. A failure leaves
standard output empty. Check the exit code before replacing a working model.

## Mapping

The UTF-8 document uses LF line endings. The `cubes` sequence follows
module and declaration order. All string values are single-quoted, with
each internal single quote doubled. A source can produce this document.

```yaml
cubes:
  - name: 'orders'
    sql_table: '"sales"."orders"'
    meta:
      pietto:
        module: 'models/shop.pietto'
        kind: 'source'
        name: 'orders'
        order_by: []
    dimensions:
      - name: 'id'
        sql: '{CUBE}."order_id"'
        type: 'number'
```

Each cube keeps its declaration name. Sources use a schema-qualified
`sql_table` with quoted physical identifiers. Tables and queries use
`sql` with the exact VERIFIED PostgreSQL text under the preserve literal
policy and rewrites off. An optional `description` precedes `meta`. A
trailing order and limit remain inside the SQL. The description and
`meta.pietto.order_by` record the final sort keys as in
[dbt export](dbt-export-v1.md#ordered-statements). A Cube request can
choose its own outer ordering.

Source fields in ordinal order and statement output columns in result
order become dimensions. The dimension keeps the logical label and its
SQL refers to the quoted physical column through `{CUBE}`. A source's
`char(n)` column is read as `CAST({CUBE}."column" AS pg_catalog.text)`, its
[value](../project-package.md#text-storages) without the padding.

| PostgreSQL storage | Cube type |
| --- | --- |
| `pg_int2`, `pg_int4`, `pg_int8`, `pg_numeric`, `pg_float8` | `number` |
| `pg_bool` | `boolean` |
| `pg_text`, `pg_varchar`, `pg_char`, `pg_uuid`, `pg_date`, `pg_timestamp` | `string` |

By default, date and timestamp dimensions are strings. Use
`--time-dimensions` to export both as [Cube time dimensions](https://docs.cube.dev/reference/data-modeling/dimensions).
This applies to source columns and to verified table and query outputs.
A PostgreSQL timestamp without time zone has no inherent offset. Pietto
adds no conversion. Check the database session and Cube query time zones
together. With both set to UTC, `2024-02-29 23:59:59.999999` belongs to
February and midnight a microsecond later belongs to March. A different
zone can move a row across a bucket boundary. Cube chooses the client
representation. The existing qualification receipt covers the default
mapping.
Each Cube request runs the inlined SQL again. Export defines no
pre-aggregations, joins between cubes, measures or primary keys.
Joins already in VERIFIED SQL stay there.

Keep custom measures in another file so regenerating the export leaves
them intact. For example, a derived cube can count the source rows.

```yaml
cubes:
  - name: 'order_metrics'
    extends: 'orders'
    measures:
      - name: 'total'
        type: 'count'
```

Teams building dbt models can also manage their Cube integration with
`cube_dbt` separately. Neither Cube nor dbt is a Pietto dependency.

## Refusals

Project loading, contract, selector and statement emission errors keep
their existing diagnostics. Export-specific refusals use `cube_input`
(exit 2) for source inputs and `cube_statement` (exit 1) for statements.
An input failure determines the exit code if both occur. Refusals name
the origin, in source and statement groups, then declaration and rule
order. No refusal chooses one winner among colliding declarations.

- Header parameters cannot be bound by a static cube. A final sort key
  must identify exactly one output column. For example, `select id` with
  `order by -id` omits the computed sort key and fails this check.
  Use `select opposite = -id` and `order by opposite` to expose it.
  A `collect` result needs
  Pietto's reassembly. A storage outside the table above has no mapping.
- Input strings, including SQL and module paths, cannot contain braces,
  a backslash, a dollar sign, a backtick, C0 or C1 controls, DEL, lone
  surrogates, U+2028, U+2029, U+FEFF, U+FFFE or U+FFFF. In particular,
  PostgreSQL text literals with octal escapes fail this check. Pietto
  preserves SQL bytes. The fixed `{CUBE}` token in a dimension is supplied
  by the exporter.
- Cube and dimension names must match `^[a-z][a-z0-9]*(_[a-z0-9]+)*$`.
  Python hard keywords are reserved. Cube also reserves `constructor` as
  a cube name and `sql` and `sql_table` as dimension names. The generated
  `cube__dimension` alias must fit PostgreSQL's 63-byte identifier limit.
- A duplicate cube name reports the entire group. A group involving a
  source counts as an input error. Select a single declaration or change
  its name in the source.
