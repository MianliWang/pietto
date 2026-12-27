### Every data test of a dbt package reads the table of the contract

`pietto export-dbt --data-tests` writes each rule of the source tables as a file,
`tests/<prefix>__<rule>.sql`, and not as dbt's own `not_null`, `unique` or `relationships`:
those would read another table where your dbt project has a source of the same name or an
`overrides:`, and would not find a duplicated key in the table that the models read.

```sql
-- tests/shop__customers.customer_key.sql
-- depends_on: {{ source('shop_sales', 'customers') }}
SELECT "s"."CustomerID" AS "id", COUNT(*) AS "rows" FROM "sales"."customers" AS "s" WHERE "s"."CustomerID" IS NOT NULL GROUP BY "s"."CustomerID" HAVING COUNT(*) > 1
```

- dbt lists each file as a singular test named after its rule, for example
  `shop__customers.id.not_null`. `--select test_name:not_null` finds none of them, and
  `--select "shop__*.not_null"` does.
- The file of a rule such as `not_null` selects every field that the source declares, so
  the dbt role needs `SELECT` on all of those columns. Where it has less, the test fails
  and dbt skips the models that read the source: grant it, or leave a field that nothing
  reads out of the shape and the contract.
- Tools that read dbt's own `not_null`, `unique` and `relationships` from the manifest,
  `pietto contract draft` among them, find none for these sources.
- A file for a parent row also counts a None in the child field that the check does not allow.
- Refused as test names (`dbt_statement`, exit `1`): two modules that give one source
  name to different tables or to different fields of one table, two names that differ only in
  case, and a file name longer than 255 bytes. Rename the source or the field.
- With `--store-failures` dbt gives an error for a test whose name is longer than 63 bytes.

The option is alpha ([dbt export](../spec/dbt-export-v1.md#source-data-tests)).
