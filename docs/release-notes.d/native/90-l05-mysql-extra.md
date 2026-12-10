### MySQL without mysql-connector-python

`pietto[execute-mysql]` now installs `pyarrow==26.0.1` alone: the
`mysql_rows` route connects with the MySQL client built into the wheel, so
the extra no longer installs `mysql-connector-python` and the route neither
checks nor imports it. An environment without it runs the route, and an
installed one of another version or a shadowing `mysql` package changes
nothing: `0.2.3` refused them with `PIE-R2001`
`EXECUTION_DEPENDENCY_MISSING` or `PIE-R2002` `EXECUTION_DRIVER_VERSION`.
The route checks PyArrow instead: an absent one is `PIE-R2001` and another
release `PIE-R2002`, before any connection, and a job of the route is
refused for them when it is submitted. `THIRD_PARTY_NOTICES.md` no longer
lists `mysql-connector-python`.
