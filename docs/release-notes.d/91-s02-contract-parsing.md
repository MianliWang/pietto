### Parse a project emission contract once per call

PostgreSQL and MySQL project emission can reuse a successful JSON parse
of the same opened contract across a batch. Each table and query still
checks the contract and its own source bindings. The ordinary compile
API rereads the files on every call.
