### Test the source tables of a dbt package

`pietto export-dbt` has a new option, `--data-tests`. The package then tests the
source tables, among other rules by the facts that
[its models rely on](../language.md#the-rules-that-a-query-relies-on): each field
without `| None` and each key is a file in `tests/`, a singular test that dbt lists by
the name of its rule, such as `shop__customers.id.not_null`.

```bash
pietto export-dbt --project shop --emission-contract contract.json \
  --prefix shop --output build/shop --data-tests
```

`dbt build --select package:shop` runs the tests of a source before the models that
read it and skips those models when one fails. Each of these tests counts what the
statement of `emit-sql --kind check` for the same rule counts, on a column with the
collation that the contract states. Without the option it does not change the package.

New refusals, each `dbt_statement` with exit `1` and only under the option: two
rules whose test names differ only in case or, for different SQL, are equal, and a
test file name longer than 255 bytes. The option is alpha, as its page says
([dbt export](../spec/dbt-export-v1.md#source-data-tests)).
