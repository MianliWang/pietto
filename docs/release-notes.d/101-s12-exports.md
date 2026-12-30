### Export declared dimensions and fixed SQLite reports

`export-dbt` and `export-cube` accept a declared model dimension with
[`--fixed-member`](../spec/request-v1.md#generate-a-report-for-one-member).
The report keeps the model key beside the value, including nulls.

`export-cube --dialect sqlite` accepts [fixed reports](../spec/cube-export-v1.md#sqlite-reports)
from `--request` or `--fixed-member`. It displays integers, exact decimal
text, dates and text as string dimensions. Ordered or limited reports,
other output types, `--time-dimensions` and SQL with reserved template
characters are refused. PostgreSQL remains the default.
