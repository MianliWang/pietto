### Check the installed compiler against its guides before committing

Run `make precommit` to replay CLI fixes and binding checks and to exercise
the documentation against a fresh development wheel. The guide checks
include project files copied from the DuckDB walkthrough. The installed
wheel also runs scalar SQL, grouping and result replay tests. Release notes and
local link checks now share the rules for fenced code blocks.

The query feedback template asks for expected rows, the target, and the
stage at which the result diverged. Use invented data in public reports.
