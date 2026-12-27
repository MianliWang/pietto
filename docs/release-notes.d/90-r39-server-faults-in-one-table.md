### The server faults that Pietto's SQL avoids are in one table

Some forms in the SQL for PostgreSQL and MySQL are there because the plain text gives
wrong rows, an error or a lost connection on the accepted server release.
[`scripts/server_faults.toml`](../../scripts/server_faults.toml) in the repository now lists these
faults, one row for each: what happens, the releases that have it, the smallest statement found
that shows it, what Pietto writes against it and where it leaves the fault, and whether the vendor
knows. Two rows hold no statement, as theirs can lose the connection. If you write SQL by hand,
or read emitted SQL and ask what a `COALESCE`, a `LIMIT 18446744073709551615` or a switch in the hint
is for, look there.

`python scripts/server_faults.py mysql`, or `postgres`, runs every row in a container of the accepted
release and prints which faults are still there. `--image` names another release.

No message or command changes, and the wheel does not hold the table.
