### Divide the SQL emission writer, its verifier and its replay by SQL form

The writer of a project's PostgreSQL and MySQL statements, the check that re-derives them and the test
suite's independent reader of the public emission document are each divided into modules by SQL form
around a shared core: scalar values, aggregates, windows, stage bodies, results, Collect and Unnest, set
operations, VALUES, joins and MySQL relation forms. Each module keeps the code it took over, with the
visibility and imports that the move needs; in the reader, the decoder function becomes a class whose
methods are its former nested functions. No statement, verdict, diagnostic or document changes.
