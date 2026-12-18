### Check exported models and group calendar data

For PostgreSQL projects, `export-dbt --model-checks` records dependencies
between selected models and asks dbt to test required columns and eligible
single integer group keys. It preserves the verified SQL. Use
`export-cube --time-dimensions` to map dates and timestamps to Cube time
dimensions. Both switches are optional. Existing invocations keep their
output and the user still operates the destination tools.
