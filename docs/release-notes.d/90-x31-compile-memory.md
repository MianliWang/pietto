### Lower peak memory when compiling a query

`compile_query` uses less memory when it checks the installed native
extension. Pietto reads the file in fixed-size chunks and still checks
every byte against the wheel's RECORD.
