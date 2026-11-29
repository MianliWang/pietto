### Emission contracts and saved-job rows nested too deeply

`emit-sql --project` and the Python compile API now read an emission
contract only when its arrays and objects nest at most 128 levels deep,
counted outside strings before the JSON is decoded, for every dialect.
Deeper bytes are refused as `emission_contract_schema` with `Emission
contract nests deeper than 128 levels.`, the reason that a valid contract
nested that deep already received, also when they are not valid JSON, even
where their first fault comes before the deep part; bytes that start with
a byte-order mark or are not UTF-8 keep those reasons. Until now such
invalid bytes got the `json` module's reason, such as `Invalid JSON
emission input: Expecting value (line 1, column 130).`, up to the
interpreter's own recursion limit, so the same bytes got different reasons
on different interpreters. Before (measured at `90333319` on Linux with
uv's CPython 3.12.13, 3.13.13 and 3.14.5, for `[` repeated d times then
`x`, through the PostgreSQL, DuckDB and SQLite readers alike): the nesting
reason from d = 9997 on 3.12.13, from 9998 on 3.13.13 and from about
40,100 on 3.14.5, whose limit follows the stack. After: from d = 129 on
each of the three. A contract nested at most 128 levels reads as before;
the exit code, the error kind, the CLI JSON shape and the PIE codes are
unchanged.

Six kinds of saved-result workspace row are now read under a bound of 32
levels, which no Pietto store exceeds, so only a damaged or edited
`store.sqlite` holds a deeper one: an operation's request and result, an
attempt's outcome as a job record or checkpoint snapshot reads it, a job's
compatibility record, a binding vector and an extraction specification.
Such a row nested deeper than 32 levels is now refused before it is
decoded, exactly as a row that is not JSON is: `operation_result` and
`inspect_job` raise `PIE-R1009` with cause `JSONDecodeError`, and the other
readers of these rows refuse it as they refuse one that is not JSON. Until
now the interpreter decided: `operation_result` returned a result row 9998
levels deep on 3.13.13 and 3.14.5 but refused it on 3.12.13 with cause
`RecursionError` (measured as above). On all three, `inspect_job` read a
compatibility row 400 levels deep and refused one of 600 levels with cause
`RecursionError`. After: such rows are refused from 33 levels on each of
the three, and a row at most 32 levels deep reads as before. The store's
other rows are read as before.
