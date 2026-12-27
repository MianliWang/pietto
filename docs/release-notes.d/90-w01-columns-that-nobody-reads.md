### Columns that a query does not read

- On `postgres_rows` and `postgres_adbc` a column that a query does not read no longer
  stops it. Before, one enum, array, `tsvector`, domain or column of an own collation
  in a table refused every query over the table, with `PIE-R2007` and
  `source_type_not_admitted`, `source_collation_not_admitted` or
  `source_collation_mismatch`. Now only a query that reads such a column is refused.
- A view may hand such a column on, as `select *` does, and a partition or an
  inheritance child may have one. A view that filters by the column or computes with it is
  refused as before.
- The same holds for a virtual generated column whose expression the routes do not
  read, and on `mysql_rows` for a `VIRTUAL` generated column
  (`source_generated_column_not_admitted`): it stops a query that reads it, or a view
  that names it.
- `mysql_rows` refuses, with the same word, a query that could lose rows through a generated
  column that it does not name. MySQL reads an indexed one in place of its expression, also where
  its type is narrower: with `balance FLOAT GENERATED ALWAYS AS (credit - debit) STORED` and an
  index on it, `where credit - debit == 0.4` gave no row in 0.2.8. The same holds for a `CAST` with
  fewer places in the expression, such as `CAST(price * rate AS DECIMAL(12,2))`, for a `VARCHAR`
  shorter than its text, and where a `TIMESTAMP` is read as a `DATETIME` or stored from one, which
  depends on the time zone of the writer. An index over such an expression counts too. The error names
  the column or the index; give it, and each `CAST` in it, a type that holds the value, or drop the
  index. See [Generated columns with an
  index](../execution.md#mysql-generated-columns).
- `source_type_not_admitted` names the column and its type, and says what to do, and
  `source_column_type_mismatch` says that the column can be left out of the query.
  `Failure.found_type` holds the type; `expected_type` is `None`, since no contract
  can state one.
- No SQL changes. See [Premise
  verification](../execution.md#premise-verification).
