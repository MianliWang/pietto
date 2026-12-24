### Accept PostgreSQL 18.7 and MySQL 8.4.13 in place of 18.6 and 8.4.12

Pietto now accepts PostgreSQL `18.7` and MySQL `8.4.13`, and no longer `18.6`
and `8.4.12`. Coming from 0.2.7, take three steps in this order, for each of the
two that you use:

1. Update the server to PostgreSQL 18.7 or MySQL 8.4.13.1, which calls itself
   `8.4.13`. Pietto 0.2.7 refuses the new server, so first finish with 0.2.7 what
   still has to run there, such as a job that waits for `recover`.
2. Change the word in each emission contract. For PostgreSQL:

   ```json
   "target": {"family": "postgres", "release": "18.7"}
   ```

   For MySQL:

   ```json
   "target": {"family": "mysql", "release": "8.4.13"}
   ```

3. Compile each query again.

A query compiled with a contract that still names the old release is BLOCKED with
`PIE-B1003` `target_release_mismatch` and a hint that names the new one, such as
`the reviewed postgres release is "18.7"`. The new commands `pietto contract
draft` and `pietto contract check` refuse to read that contract, with
`emission_contract_schema` and exit code 2. `postgres_rows`, `postgres_adbc` and
`mysql_rows` refuse a server of the old release with `server_version_mismatch`
before a statement of the query runs. The move changes no SQL text and no JSON
key, only the release that the documents name.

Update a server that only runs SQL from an earlier Pietto as well. PostgreSQL
18.6 can return wrong rows for three outer JOINs with a constant test and for a
JOIN of a table with itself on a unique key, and 18.7 does not. MySQL 8.4.12 can
lose rows where a statement reads a grouped, DISTINCT, limited or windowed
relation twice, and 8.4.13 does not. Most other wrong rows on MySQL that
entries of this release name come from both, so compile that SQL again too.

What 0.2.7 stored stays bound to 0.2.7, as with every new version:
`load_bundle` refuses its bundles with `PIE-R1005`, and `recover`,
`open_saved_read` and every other call on a saved job except `inspect_job`
refuse it with `PIE-R1009` `job_code_mismatch`. The bytes are kept. An
environment with 0.2.7 still reads a stored result, which needs no server, but
it cannot run a bundle or a job on the new servers: compile the query again
instead.

The images behind the tests are in the
[support matrix](../spec/support-matrix-v1.md#targets-and-accepted-releases), and
the rule for such a move is in the
[compatibility policy](../spec/compatibility-policy-v1.md#target-releases-and-pins).
